"""Production catalogue profiles on reference courses and published coast reaches."""

import json
from dataclasses import dataclass
from functools import cache
from math import dist, isfinite, pi, sin, tau
from time import perf_counter

import atlas_native

COPPERHEAD = not hasattr(atlas_native, "catalogue_items")

# Reference file names predate the catalogue keys. Keep the names independent
# of table order so adding a form cannot silently reassign a reference.
ALIASES = {
    "skerry-strandflat": "skerry",
    "headland-and-bay": "headland",
    "barrier-and-lagoon": "barrier",
    "reef-fringed": "reef",
    "steam-fractured": "steam",
    "breached": "breach",
    "crystalline": "crystal",
    "canyon-cut": "canyon",
    "mesa-and-butte": "mesa",
    "lobate-flow-front": "lobate",
    "sag-rim": "sag",
    "lobate-shield": "shield",
    "gullied-cone": "gullied",
    "collapse-scalloped": "collapse",
    "fissure-row": "fissure",
    "scoria-cone": "scoria",
    "alpine-glaciated": "alpine",
    "cordilleran-dissected": "cordillera",
    "fault-block-front": "fault-block",
    "fold-thrust-belt": "fold-belt",
    "worn-massif": "massif",
    "subduction-trench": "trench",
    "fresh-ejecta": "fresh-crater",
    "terraced-complex": "complex-crater",
    "eroded-astrobleme": "astrobleme",
    "stepped-cataract": "cataract",
    "ledge-rapids": "rapids",
    "volcanic-arc": "arc",
    "hotspot-track": "hotspot",
    "barrier-chain": "barrier",
    "atoll-ring": "atoll",
    "drowned-archipelago": "drowned",
}


def rulers(low, high):
    if not (0 < low <= high and isfinite(high)):
        raise ValueError("Expected positive ruler lengths in increasing order")
    result = []
    while low <= high * 1.0001 and isfinite(low):
        result.append(low)
        low *= 2.0
    return result


@dataclass(frozen=True)
class Extent:
    name: str
    length: float
    bend: float
    finest: float
    coarsest: float
    rulers: list[float]
    bodies_floor: float

    def anchor(self):
        return [
            (self.length * i / 120, self.bend * sin(i / 120 * tau * 0.7))
            for i in range(121)
        ]


REGION = Extent("region", 60000, 3000, 100, 32000, rulers(125, 16000), 0.02)
WORLD = Extent("world", 800000, 60000, 1000, 512000, rulers(32000, 256000), 0.002)
FALLS = Extent("falls", 4096, 100, 4, 2048, rulers(8, 1024), 0.25)
EXTENTS = {e.name: e for e in (REGION, WORLD, FALLS)}


@dataclass(frozen=True)
class ChainCourse:
    offshore: bool
    closed: bool
    head: float
    reach: float

    @classmethod
    def from_facts(cls, facts):
        course = facts["course"]
        return cls(
            facts["favour"]["setting"]["open_ocean"] == 0,
            course["closed"],
            course["head"],
            course["reach"],
        )

    def placement(self, length, head, least, measure):
        # Match the ring diameter for atolls and the leading island for open chains.
        size = length / self.reach if self.closed else head / self.head
        site = (
            {"Offshore": [((length * i / 256, 0), (0, -1)) for i in range(257)]}
            if self.offshore
            else {"Plume": {"head": (0, 0), "heading": 0}}
        )
        return {
            "site": site,
            "size": size,
            "head": head / size if self.closed else self.head,
            "length": length / self.reach,
            "finest": least / 2,
            # Measure at the reference resolution. Draw at the narrowest island's resolution.
            "outline_step": least / 4 if measure else 1.0,
            "width_fraction": 0.0 if measure else 0.25,
        }


@dataclass(frozen=True)
class Form:
    name: str
    key: str
    neighbour: str
    chain: ChainCourse | None = None

    @property
    def extents(self):
        return (
            (FALLS,) if self.key.startswith(("brink/", "gorge/")) else (REGION, WORLD)
        )


@cache
def forms(chains=False):
    result = {}
    if COPPERHEAD:
        from atlas.generation.copperhead.catalogues.landforms.profiles import GROUPS

        for family, items in GROUPS.items():
            for i, item in enumerate(items):
                name = ALIASES.get(item.key, item.key)
                neighbour = items[(i + 1) % len(items)].key
                result[name] = Form(
                    name, f"{family}/{item.key}", ALIASES.get(neighbour, neighbour)
                )
        return result
    for row in json.loads(atlas_native.catalogue_items()):
        family = row["id"].removesuffix("-form")
        if (
            family
            not in ("coast", "rim", "edifice", "crater", "mountain", "cascade", "chain")
            or (family == "chain") != chains
        ):
            continue
        items = row["items"]
        for i, item in enumerate(items):
            key = item["id"]
            neighbour = items[(i + 1) % len(items)]["id"]
            if family == "coast":
                neighbour = next(
                    (c["form"] for c in item["facts"]["children"] if c["form"] != key),
                    key,
                )
            for kind in ("brink", "gorge") if family == "cascade" else (family,):
                suffix = f"-{kind}" if family == "cascade" else ""
                name = ALIASES.get(key, key) + suffix
                if name in result:
                    raise ValueError(f"Duplicate profile name {name}")
                result[name] = Form(
                    name,
                    f"{kind}/{key}",
                    ALIASES.get(neighbour, neighbour) + suffix,
                    ChainCourse.from_facts(item["facts"]) if chains else None,
                )
    return result


def selected(table, names):
    unknown = set(names) - table.keys()
    if unknown:
        raise ValueError(
            f"Unknown form(s) {', '.join(sorted(unknown))}. Available: {', '.join(table)}"
        )
    return [table[name] for name in names] if names else list(table.values())


def part(key, *, strength=1.0, start=0.0, grain=0.0, figures=None):
    return {
        "form": key,
        "strength": strength,
        "from": start,
        "grain": grain,
        "figures": figures,
    }


def profile_figures(key, knots):
    if not COPPERHEAD:
        return atlas_native.profile_figures(key, knots)
    from atlas.generation.copperhead.catalogues.landforms.profiles import BY_KEY
    from atlas.generation.copperhead.catalogues.selection import ramp

    c = BY_KEY[key].shape
    curves = dict(
        roughness=c.roughness.amplitude,
        inlets=c.inlets.rate,
        capes=c.capes.rate,
        islands=c.bodies.rate,
    )
    return {name: [ramp(curve, r) for r in knots] for name, curve in curves.items()}


def trial(p):
    from dataclasses import replace
    from atlas.generation.copperhead.catalogues.landforms.profiles import BY_KEY

    c = BY_KEY[p["form"]].shape
    if values := p["figures"]:
        c = replace(
            c,
            roughness=replace(c.roughness, amplitude=tuple(values["roughness"])),
            inlets=replace(c.inlets, rate=tuple(values["inlets"])),
            capes=replace(c.capes, rate=tuple(values["capes"])),
            bodies=replace(c.bodies, rate=tuple(values["islands"])),
        )
    return c.to_packed(p["strength"])


def shape(course, parts, finest, coarsest, seeds, measure_at=()):
    if COPPERHEAD:
        import numpy as np
        from atlas.generation.copperhead import forms as production

        length = sum(dist(a, b) for a, b in zip(course, course[1:]))
        packed = [trial(p) for p in parts]
        stops = [p["from"] for p in parts[1:]] + [length]
        runs = [(p["from"], stops[i], i, i, p["grain"]) for i, p in enumerate(parts)]
        outlines = [(np.asarray(course, dtype=np.float64), False, runs)]
        results = []
        for seed in seeds:
            lines, detached = production.shape(
                seed,
                ("formation.margin", "formation.field"),
                packed,
                [(1, finest, coarsest)],
                outlines,
                [],
            )
            courses = [line.tolist() for line in lines]
            rings = [body.tolist() for _, body in detached]
            results.append(
                atlas_native.describe_shore(courses, rings, list(measure_at))
                if measure_at
                else dict(courses=courses, rings=rings)
            )
        return results
    return atlas_native.shape_profiles(
        [{"points": course, "parts": [dict(p, draw=i) for i, p in enumerate(parts)]}],
        [],
        (finest, coarsest, coarsest / 4),
        ("coast-forms", list(seeds)),
        list(measure_at),
    )


def measure(shore, lengths):
    start = perf_counter()
    result = atlas_native.describe_shore(
        shore["courses"], shore.get("rings", []) + shore.get("reefs", []), lengths
    )
    return {
        **{k: shore.get(k) for k in ("profile", "extent", "about")},
        "seconds": perf_counter() - start,
        **result,
    }


def gallery(form):
    other = forms()[form.neighbour]
    for extent in form.extents:
        cases = [
            ("s", [part(form.key)], [1, 2, 3]),
            ("strength 0.5", [part(form.key, strength=0.5)], [1]),
            ("strength 1.5", [part(form.key, strength=1.5)], [1]),
            ("grain across", [part(form.key, grain=pi / 2)], [1]),
            (
                f"into {other.name}",
                [part(form.key), part(other.key, start=extent.length / 2)],
                [1],
            ),
        ]
        for label, parts, seeds in cases:
            start = perf_counter()
            panels = shape(
                extent.anchor(), parts, extent.finest, extent.coarsest, seeds
            )
            seconds = (perf_counter() - start) / len(seeds)
            for seed, panel in zip(seeds, panels, strict=True):
                title = f"s{seed}" if len(seeds) > 1 else label
                yield {
                    **panel,
                    "profile": f"{form.name} {extent.name} {title}",
                    "extent": extent.name,
                    "about": f"{seconds:.2f}s",
                }


def reroll(reaches, finest, coarsest):
    """Time the whole set and isolate the longest reach behind nearby fences."""
    keys = [f.key for f in forms().values() if f.key.startswith("coast/")]
    lines = []
    for reach in reaches:
        key = "coast/" + reach["form"]
        if key not in keys:
            raise ValueError(f"Unknown coast form {key}")
        if len(reach["course"]) >= 2:
            lines.append({"points": reach["course"], "parts": [part(key, grain=None)]})
    if not lines:
        raise ValueError("Expected at least one reach with two or more points")
    timings = {}

    def run(case, batch, fences, seed):
        start = perf_counter()
        (shaped,) = atlas_native.shape_profiles(
            batch, fences, (finest, coarsest, coarsest), ("reroll", [seed]), []
        )
        elapsed = perf_counter() - start
        timings[case] = {"seconds": elapsed, "points": sum(map(len, shaped["courses"]))}

    run("all", lines, [], 1)

    def length(line):
        points = line["points"]
        return sum(map(dist, points, points[1:]))

    target = max(lines, key=length)

    def bounds(line):
        return [(min(axis), max(axis)) for axis in zip(*line["points"], strict=True)]

    box = bounds(target)

    def near(line):
        return all(
            a <= d + coarsest and b >= c - coarsest
            for (a, b), (c, d) in zip(bounds(line), box, strict=True)
        )

    fences = [line["points"] for line in lines if line is not target and near(line)]
    key = target["parts"][0]["form"]
    other = keys[(keys.index(key) + 1) % len(keys)]
    size = length(target)
    for label, seed, parts in [
        ("form", 1, [part(other, grain=None)]),
        ("seed", 2, target["parts"]),
        ("blend", 1, [part(key, grain=None), part(other, grain=None, start=size / 2)]),
    ]:
        run(label, [{**target, "parts": parts}], fences, seed)
        timings[label]["fraction"] = (
            timings[label]["seconds"] / timings["all"]["seconds"]
        )
    return {
        "form": key,
        "other": other,
        "length_m": size,
        "reaches": len(lines),
        "fences": len(fences),
        "timings": timings,
    }
