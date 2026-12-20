"""Controlled flat sites for the discrete Copperhead magic catalogues."""

import json
from dataclasses import dataclass, replace
from functools import lru_cache
from pathlib import Path
from time import perf_counter

import numpy as np
from atlas.generation.copperhead.arrays import identity
from atlas.generation.copperhead.catalogues import magic
from atlas.generation.copperhead.catalogues.fields import Drift
from atlas.generation.copperhead.catalogues.magic.hallowed import Parting
from atlas.generation.copperhead.families import magic as family
from atlas.generation.copperhead.grid import Grid, gaussian
from atlas.generation.copperhead.scale import Scale
from matplotlib.colors import LinearSegmentedColormap, PowerNorm
from matplotlib.patches import Rectangle
from shapely.geometry import mapping

from .sheets import plt

SPAN = 32_000
N = 192
BG = "#0b1019"
INK = "#f5f2e9"
MUTED = "#acbdcc"


@dataclass(frozen=True)
class Study:
    colors: tuple[str, ...]
    panels: tuple[tuple[str, str], ...]
    inputs: tuple[str, ...] = ()


STUDIES = {
    "fire": Study(
        ("#140f20", "#562139", "#c94129", "#ff923a", "#ffdf85", "#fffdef"),
        (
            ("conductance", "Rock conductance"),
            ("cores", "Stored cores"),
            ("veins", "Conduction →"),
            ("energy", "Radiated and stored energy"),
            ("buried", "Buried reservoirs"),
            ("halo", "Diffuse radiation"),
            ("altered", "Conductive record"),
            ("spent", "Spent pathways"),
        ),
    ),
    "greenwood": Study(
        ("#09191e", "#104343", "#18806c", "#64bc74", "#d6ea79", "#feffdb"),
        (
            ("substrate", "Receptive substrate"),
            ("reservoirs", "Reservoir stock"),
            ("connections", "Root connections"),
            ("vitality", "Connected vitality"),
            ("transmission", "Sap exchange"),
            ("age", "Time occupied"),
            ("front", "Growing tips"),
            ("dormant", "Dormant reserves"),
        ),
    ),
    "salt": Study(
        ("#111725", "#28405d", "#508ba4", "#a0d7d9", "#faf4d8", "#ffa77b"),
        (
            ("permeability", "Open pores"),
            ("dissolved", "Mobile brine"),
            ("saturation", "Saturation"),
            ("deposit", "Crystalline residue"),
            ("ancient", "First precipitation"),
            ("released", "Dissolved again"),
            ("recent", "Latest generation"),
            ("front", "Crystallization fronts"),
        ),
    ),
    "veil": Study(
        ("#100f23", "#332967", "#7645a7", "#d478da", "#ffb7cb", "#fff7ef"),
        (
            ("first", "Greenwood vitality"),
            ("second", "Salt residue"),
            ("strain", "Interference"),
            ("tear", "Opened tears"),
            ("seams", "Fracture network"),
            ("residual", "Unrelieved strain"),
            ("openings", "Stable openings"),
            ("distortion", "Displaced space →"),
        ),
        ("greenwood", "salt"),
    ),
    "hallowed": Study(
        ("#111527", "#403b70", "#9e6381", "#eca467", "#ffdf98", "#fffde4"),
        (
            ("anchors", "Anchors"),
            ("boundary", "Boundary strength"),
            ("interior", "Enclosure"),
            ("sanctity", "Sanctity"),
            ("permeability", "Permeability"),
            ("incoming", "Incident force"),
            ("displaced", "Diverted force →"),
            ("east", "Transmitted force"),
        ),
    ),
}


def register(sub, out):
    p = sub.add_parser("magic", help="Study discrete magical geography on flat ground")
    p.add_argument("--system", choices=magic.MODELS)
    p.add_argument("--seed", type=int, default=7)
    p.add_argument("--out", type=Path, default=out)
    p.add_argument(
        "--stages",
        type=int,
        nargs=2,
        metavar=("ROW", "COL"),
        choices=range(3),
        default=(1, 1),
    )
    mode = p.add_mutually_exclusive_group()
    mode.add_argument("--overview-only", action="store_true")
    mode.add_argument("--no-scales", action="store_true")
    mode.add_argument("--scales-only", action="store_true")


def window(centre, span):
    x, y = centre
    bounds = (x - span / 2, y - span / 2, x + span / 2, y + span / 2)
    return Scale(bounds=bounds, latitudes=None, cylindrical=False), Grid.cover(
        bounds, span / N
    )


@dataclass
class Sample:
    occurrence: family.Occurrence
    causes: tuple["Sample", ...] = ()

    def child(self):
        f = self.occurrence
        scale, grid = window(f.focus(0.22), f.grid.step * N / 5)
        return self.refine(scale, grid)

    def refine(self, scale, grid):
        sources = tuple(c.refine(scale, grid) for c in self.causes)
        inputs = tuple(c.occurrence.influence() for c in sources)
        detail = family.refine(self.occurrence, scale, grid, inputs)
        if detail is None:
            raise ValueError(
                f"No {self.occurrence.subject.domain.model.name} reaches {scale.bounds}"
            )
        return Sample(detail, sources)


def incident_force(f):
    """The flat study supplies its own passing current, including the parent bend."""
    pattern = magic.HALLOWED.develop(f)
    incoming = f.carried("east") if f.prior else np.exp(-(((f.y - 900) / 7900) ** 2))
    strength = pattern.fields["sanctity"]
    extra = np.maximum(0, strength - f.carried("sanctity")) if f.prior else strength
    across = f.carried("north") if f.prior else np.zeros_like(incoming)
    flow = Parting(extra, 0, wraps=False)(
        Drift(incoming, across), np.ones_like(incoming)
    )
    east, north = flow.east, flow.north
    rim = np.maximum(0, np.hypot(east, north) - incoming)
    return replace(
        pattern,
        fields=dict(
            pattern.fields, incoming=incoming, east=east, north=north, displaced=rim
        ),
        focus=pattern.focus + pattern.fields["boundary"] * gaussian(rim, 2),
    )


@lru_cache(maxsize=4)
def sample(name, seed, style=(1, 1, 1)):
    scale, grid = window((0, 0), SPAN)
    sources = tuple(sample(source, seed) for source in STUDIES[name].inputs)
    inputs = tuple(c.occurrence.influence() for c in sources)
    site = {"greenwood": (-3100, 0), "salt": (2800, 0)}.get(name, (0, 0))
    model = magic.MODELS[name]
    if model is magic.HALLOWED:
        model = replace(model, develop=incident_force)
    return Sample(
        family.establish(
            family.Origin(identity(seed, name), seed, site, model, style), scale, grid, inputs
        ),
        sources,
    )


def label(s):
    d = s.occurrence.subject.domain
    return "  ·  ".join(axis.choices[i] for axis, i in zip(d.model.axes, d.style, strict=True))


def limits(values):
    # Keep one transfer function throughout a physical comparison.
    return max(1e-8, *(float(np.quantile(v, 0.998)) for v in values))


def plot(ax, s, field, caption, maximum=None):
    f = s.occurrence
    name = f.subject.domain.model.name.lower()
    if field in ("first", "second"):
        name = STUDIES[name].inputs[int(field == "second")]
    v = f.pattern.fields
    z = v[field]
    ceiling = maximum or limits([z])
    palette = LinearSegmentedColormap.from_list(name, STUDIES[name].colors)
    ax.imshow(
        z, cmap=palette, norm=PowerNorm(0.51, 0, ceiling, clip=True), origin="lower"
    )
    if field == "distortion":
        y, x = np.indices(z.shape)
        x = x + v["east"] / f.grid.step
        y = y + v["north"] / f.grid.step
        for a, b in ((x, y), (x.T, y.T)):
            ax.plot(a[:, ::10], b[:, ::10], color="#c3e9ff", alpha=0.76, lw=0.55)
        ax.set(xlim=(-0.5, N - 0.5), ylim=(-0.5, N - 0.5))
    if field in ("veins", "distortion", "displaced"):
        stride = 9
        u, w = v["east"], v["north"]
        # Select a strong sample inside each block so thin veins retain direction.
        m = np.hypot(u, w)
        from scipy.ndimage import maximum_filter

        iy, ix = np.where((m == maximum_filter(m, stride)) & (m > 0.04 * m.max()))
        d = m[iy, ix]
        ax.quiver(
            ix,
            iy,
            u[iy, ix] / d,
            w[iy, ix] / d,
            angles="xy",
            scale_units="xy",
            scale=0.11,
            color="#ffffff",
            width=0.0039,
            pivot="mid",
            alpha=0.86,
        )
    ax.set_axis_off()
    ax.set_title(caption, color=INK, fontsize=11, loc="left", pad=7)
    ax.text(
        0.965,
        0.037,
        f"{ceiling:.2g}" if field != "distortion" else f"{ceiling:.0f} m",
        color=INK,
        fontsize=8.5,
        ha="right",
        va="bottom",
        transform=ax.transAxes,
        bbox={"fc": BG, "ec": "none", "alpha": 0.76, "pad": 2.5},
    )


def sheet(rows, cols, title, description):
    fig, axes = plt.subplots(
        rows,
        cols,
        squeeze=False,
        figsize=(cols * 4.1 + 0.5, rows * 4.47 + 1.05),
        facecolor=BG,
    )
    h = fig.get_figheight()
    fig.subplots_adjust(
        left=0.035,
        right=0.98,
        top=1 - 1.3 / h,
        bottom=0.21 / h,
        wspace=0.065,
        hspace=0.155,
    )
    fig.text(0.035, 1 - 0.38 / h, title, fontsize=17, color=INK, weight="bold")
    fig.text(
        0.035,
        1 - 0.68 / h,
        description + "    /    Corner numbers give the colour ceiling",
        color=MUTED,
        fontsize=10,
    )
    return fig, axes


def save(fig, path):
    path.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(path, dpi=115, facecolor=BG)
    plt.close(fig)
    return path


def export(s, folder, stem):
    """Plain planar geometry, lineage and numeric channels for inspection."""
    o = s.occurrence
    feature = o.subject
    domain = feature.domain
    rows = []
    for item in (feature, *o.pattern.paths):
        rows.append(
            {
                "id": str(item.id),
                "parent": str(item.parent) if item.parent else None,
                "role": domain.model.name if item is feature else item.domain.kind,
                "geometry": mapping(item.geometry),
                **(
                    {"width_m": item.domain.width, "force": item.domain.force}
                    if item is not feature
                    else {}
                ),
            }
        )
    info = {
        "seed": domain.seed,
        "style": domain.style,
        "axes": label(s),
        "causes": [str(c) for c in domain.causes],
        "host": str(domain.host) if domain.host else None,
        "centres_m": o.grid.centres,
        "step_m": o.grid.step,
        "quantity": domain.model.quantity,
        "reach": mapping(feature.effects[0].footprint),
        "retained": {e.kind: mapping(e.footprint) for e in feature.effects[1:]},
        "features": rows,
    }
    raw, meta = folder / f"{stem}.npz", folder / f"{stem}.json"
    np.savez_compressed(raw, **o.pattern.fields)
    meta.write_text(json.dumps(info, separators=(",", ":")) + "\n")
    return [raw, meta]


def survey(args, name):
    model = magic.MODELS[name]
    quantity = model.quantity
    folder = args.out / name
    folder.mkdir(parents=True, exist_ok=True)
    title = f"{model.name}    /    {quantity.capitalize()}    •    Seed {args.seed}"

    def file(kind):
        return folder / f"{name}_{kind}_s{args.seed}.png"

    @lru_cache(maxsize=9)
    def case(i, j):
        return sample(name, args.seed, (i, j, (i + j + 2) % 3))

    paths = []
    if not args.scales_only:
        cases = [case(i, j) for i in range(3) for j in range(3)]
        maximum = limits([s.occurrence.influence().amount for s in cases])
        fig, axes = sheet(
            3, 3, title, "32 km    /    One scale across all nine settings"
        )
        for ax, s in zip(axes.flat, cases, strict=True):
            plot(ax, s, quantity, label(s), maximum)

        paths.append(save(fig, file("plan")))
        i, j = args.stages
        s = case(i, j)
        fig, axes = sheet(2, 4, title, label(s))
        for ax, (field, caption) in zip(axes.flat, STUDIES[name].panels, strict=True):
            plot(ax, s, field, caption)
        paths.append(save(fig, file("stages")))
        paths.extend(export(case(1, 1), folder, f"{name}_s{args.seed}"))
        if (i, j) != (1, 1):
            paths.extend(export(s, folder, f"{name}_{i}_{j}_s{args.seed}"))
    if not args.no_scales:
        fig, axes = sheet(
            3, 3, title, "Boxes locate each next window    /    One scale per row"
        )
        for i, row in enumerate(axes):
            root = case(i, i)
            child = root.child()
            group = [root, child, child.child()]
            maximum = limits([s.occurrence.influence().amount for s in group])
            for j, (ax, s) in enumerate(zip(row, group, strict=True)):
                caption = (
                    "32 km   /   " + model.axes[0].choices[i],
                    "6.4 km   /   5×",
                    "1.28 km   /   25×",
                )[j]
                plot(ax, s, quantity, caption, maximum)
                if j < 2:
                    g = s.occurrence.grid
                    next_grid = group[j + 1].occurrence.grid
                    x, y, *_ = next_grid.centres
                    start = ((x - g.x[0]) / g.step - 0.1, (y - g.y[0]) / g.step - 0.1)
                    ax.add_patch(
                        Rectangle(start, N / 5, N / 5, ec="#e8f9fe", fc="none", lw=1.4)
                    )
                if i == 1 and j:
                    paths.extend(export(s, folder, f"{name}_{5**j}x_s{args.seed}"))
        paths.append(save(fig, file("scales")))
    return paths


def run(args):
    names = [args.system] if args.system else list(magic.MODELS)
    paths = []
    if not args.scales_only:
        fig, axes = sheet(
            len(names),
            3,
            f"Magical geography    /    Seed {args.seed}",
            "32 km    /    Flat ground    /    Relative magical quantities",
        )
        for row, name in zip(axes, names, strict=True):
            s = sample(name, args.seed)
            model = magic.MODELS[name]
            for ax, k in zip(row, (3, 2, 7), strict=True):
                field, caption = STUDIES[name].panels[k]
                plot(
                    ax, s, field, f"{model.name}   /   {caption}" if k == 3 else caption
                )
        paths.append(save(fig, args.out / f"{args.system or 'magic'}_s{args.seed}.png"))
    if not args.overview_only:
        for name in names:
            start = perf_counter()
            paths.extend(survey(args, name))
            print(f"{name}   {perf_counter() - start:.1f}s", flush=True)
    return paths
