"""Inspection of the production landmass process, with an optional isolated V2 reference."""

import json
import subprocess
from collections import Counter
from pathlib import Path
from time import perf_counter


def register(sub, out):
    p = sub.add_parser(
        "continents", help="Inspect Copperhead continental formation and a child coast"
    )
    p.add_argument("--seed", type=int, default=7)
    p.add_argument("--roll", type=int, default=0)
    focus = p.add_mutually_exclusive_group()
    focus.add_argument(
        "--focus-coast",
        choices=("margin", "bottleneck_bay", "sound_island", "key_arc"),
        help="Refine the largest visible reach of this kind",
    )
    focus.add_argument(
        "--focus-island",
        action="store_true",
        help="Refine the largest developed island bank",
    )
    p.add_argument("--quality", choices=["draft", "standard", "fine"], default="draft")
    p.add_argument(
        "--extent-km",
        nargs=2,
        type=float,
        default=[6000, 3000],
        metavar=("WIDTH", "HEIGHT"),
    )
    p.add_argument(
        "--latitudes",
        nargs=2,
        type=float,
        default=[-70, 70],
        metavar=("SOUTH", "NORTH"),
    )
    p.add_argument(
        "--planar",
        action="store_true",
        help="Use a flat, unwrapped frame without latitude",
    )
    p.add_argument("--count", type=int)
    for control in ("land-fraction", "size-variation", "fragmentation", "roughness"):
        p.add_argument("--" + control, type=float)
    p.add_argument(
        "--compare-v2",
        action="store_true",
        help="Build and run the standalone V2 reference",
    )
    p.add_argument("--out", type=Path, default=out)


def reference(scale, controls, seed):
    from shapely.geometry import shape
    from atlas.generation.copperhead.spatial import crop, union

    request = dict(
        bounds=scale.bounds,
        seed=seed,
        geography=dict(
            cylindrical=True,
            south=scale.latitudes[0],
            north=scale.latitudes[1],
            projection="equalArea",
        )
        if scale.latitudes
        else None,
        scale=dict(quality=scale.quality, level=0, adaptive=scale.adaptive),
        controls=dict(
            count=controls.count,
            sizeVariation=controls.size_variation,
            landFraction=controls.land_fraction,
            fragmentation=controls.fragmentation,
            roughness=controls.roughness,
        ),
    )
    cmd = [
        "cargo",
        "+stable",
        "run",
        "--quiet",
        "--locked",
        "--release",
        "-p",
        "atlas-generation-v2",
        "--example",
        "continents",
    ]
    result = json.loads(
        subprocess.run(
            cmd,
            input=json.dumps(request),
            stdout=subprocess.PIPE,
            check=True,
            text=True,
        ).stdout
    )
    return union(crop(shape(g), scale) for g in result["land"]), result["seconds"]


def measure(surface, scale, elapsed):
    from atlas.generation.copperhead.spatial import copies, polygons, union
    from shapely.affinity import translate

    areas = []
    groups = []
    for p in sorted(polygons(surface), key=lambda g: -g.area):
        if scale.cylindrical and p.intersects(scale.frame.boundary):
            for q in groups.copy():
                if any(
                    translate(p, xoff=x).intersects(q)
                    for x in (-scale.width, scale.width)
                ):
                    groups.remove(q)
                    p = p.union(q)
            groups.append(p)
        else:
            areas.append(p.area)
    areas.extend(q.area for q in groups)
    coast = union(copies(surface, scale)).boundary
    length = (
        0
        if coast is None
        else coast.intersection(scale.frame)
        .difference(scale.frame.boundary)
        .simplify(scale.detail)
        .length
    )
    return dict(
        seconds=elapsed,
        land_share=surface.area / scale.frame.area,
        connected_km2=sorted((a / 1e6 for a in areas), reverse=True),
        coast_km=length / 1000,
    )


def draw(ax, shape, colour="#e6ce95", edge="#f8ebc7"):
    from shapely.geometry.polygon import orient
    from shapely.plotting import patch_from_polygon
    from atlas.generation.copperhead.spatial import polygons

    for poly in polygons(shape):
        ax.add_patch(
            patch_from_polygon(orient(poly), facecolor=colour, edgecolor=edge, lw=0.3)
        )


def panel(ax, scale, title, note):
    a, b, c, d = scale.bounds
    ax.set(
        xlim=(a, c),
        ylim=(b, d),
        aspect="equal",
        xticks=[],
        yticks=[],
        facecolor="#103b4a",
    )
    ax.spines[:].set_visible(False)
    ax.set_title(title, loc="left", fontsize=12, weight="bold", color="#173846", pad=9)
    ax.set_xlabel(note, fontsize=9, color="#385461", labelpad=7)


def coastal_sites(product):
    from atlas.generation.copperhead.catalogues.coastal_systems import (
        CoastalSystemStyle,
    )

    from .features import coastal_systems, coasts

    scale = product.scale
    west = scale.bounds[0]
    for land in product.land:
        for site in land.margins:
            x, y = site.centre
            if scale.cylindrical:
                x = west + (x - west) % scale.width
            model = site.model
            system = isinstance(model, CoastalSystemStyle)
            yield dict(
                key=site.key,
                form=site.form,
                centre=(x, y),
                span_m=site.span,
                kind=coastal_systems.key(model) if system else "margin",
                setting=coastal_systems.label(model) if system else coasts.label(model),
            )


def family_summary(product, parent=None):
    from .features import islands

    family = product.islands
    prior = {s.id for s in parent.islands.subjects} if parent else set()
    current = {s.id for s in family.subjects}
    waiting = {s.id for s in parent.islands.pending} if parent else set()
    chains = {m.id: m.origin.chain_id for m in product.land if m.origin.chain_id}
    return dict(
        resolve_m=product.scale.resolve_m,
        detail_m=product.scale.detail,
        distributions=len({d.id for d in family.distributions}),
        inherited_subjects=len(current & prior),
        new_subjects=len(current - prior),
        bodies=len(family.resolved),
        bank_cuts=Counter(
            islands.cut_name(s.domain.bank) for s in family.resolved if s.domain.bank
        ),
        without_outline=len(family.pending),
        decomposed=sum(s.decomposed for s in family.subjects),
        inherited_sites_outlined=sum(s.id in waiting for s in family.resolved),
        chains=len(set(chains.values())),
        chain_members=len(chains),
        satellites=sum(
            s.parent is not None and s.id not in chains for s in family.subjects
        ),
    )


def summary(metrics):
    return (
        f"{metrics['land_share']:.1%} land    /    {len(metrics['connected_km2']):,} connected bodies"
        f"    /    {metrics['coast_km']:,.0f} km of coast    /    {metrics['seconds']:.2f} s"
    )


def render(path, w, trace, child, stats, baseline):
    from matplotlib.figure import Figure
    from matplotlib.collections import LineCollection
    from shapely import get_parts
    from atlas.generation.copperhead.spatial import crop

    fig = Figure(figsize=(14, 12.8), facecolor="#faf7ee")
    axes = fig.subplots(3, 2).ravel()
    fig.subplots_adjust(
        left=0.04, right=0.96, bottom=0.052, top=0.895, wspace=0.07, hspace=0.34
    )
    fig.text(
        0.04,
        0.954,
        "Continental formation",
        fontsize=24,
        weight="bold",
        color="#123d48",
    )
    s = w.scale
    fig.text(
        0.04,
        0.925,
        f"COPPERHEAD     /     SEED {stats['seed']}     /     {s.quality.upper()}     /     {s.width / 1000:,.0f} × {s.height / 1000:,.0f} KM     /     COAST MEASURED AT {s.detail / 1000:.2f} KM",
        fontsize=10,
        color="#476470",
    )
    palette = ("#d8af75", "#92c0a3", "#e1cf9c", "#9bb0cc", "#d99b85")
    panel(
        axes[0],
        s,
        "01    Continental growth",
        "Colour identifies a growth front. White lines trace the plan that guided it.",
    )
    for i, m in enumerate(trace.stages.get("growth", ())):
        draw(axes[0], crop(m.geometry, s), palette[i % len(palette)])
        for dx in (-s.width, 0, s.width) if s.cylindrical else (0,):
            axes[0].add_collection(
                LineCollection(
                    trace.skeletons[m.id] + [dx, 0], colors="#fcfbeb", lw=0.9
                )
            )
    panel(
        axes[1],
        s,
        "02    Breakup and offshore chains",
        "Rift axes in red, chain tracks in blue and raised islands in gold",
    )
    for m in trace.stages.get("chains", ()):
        draw(
            axes[1],
            crop(m.geometry, s),
            "#9bc1ae" if m.origin.track is None else "#ffbf59",
        )
        for g, colour in [(m.origin.track, "#66def4"), (m.origin.axis, "#f57250")]:
            for line in get_parts(g):
                if line.geom_type == "LineString":
                    axes[1].plot(*line.xy, color=colour, lw=1.1)
    panel(
        axes[2],
        s,
        "03    Coast reaches and island sites",
        f"{stats['family']['distributions']} shelf distributions    /    {len(w.islands.resolved)} bodies    /    {len(w.islands.pending)} sites without outlines",
    )
    draw(axes[2], w.surface, "#a5c8b6")
    for sites, colour, size in [
        (w.islands.pending, "#9adff0", 4),
        (w.islands.resolved, "#ffb340", 12),
    ]:
        axes[2].scatter(
            [p.centre.x for p in sites],
            [p.centre.y for p in sites],
            s=size,
            color=colour,
            zorder=3,
            linewidths=0,
        )
    if child:
        axes[2].plot(*child.domain.exterior.xy, color="white", lw=1.2)
    panel(
        axes[3],
        child.scale if child else s,
        "04    "
        + stats.get("focus", {})
        .get("kind", "refined coast")
        .replace("_", " ")
        .capitalize(),
        f"{stats['child']['family']['inherited_subjects']} inherited in gold    /    "
        f"{stats['child']['family']['new_subjects']} new in blue    /    "
        f"{stats['child']['family']['inherited_sites_outlined']} gained an outline"
        if child
        else "No coast intersects the frame.",
    )
    if child:
        draw(axes[3], child.surface)
        inherited = {s.id for s in w.islands.subjects}
        for sites, filled in [
            (child.islands.pending, False),
            (child.islands.resolved, True),
        ]:
            colours = ["#ffb340" if s.id in inherited else "#9adff0" for s in sites]
            axes[3].scatter(
                [s.centre.x for s in sites],
                [s.centre.y for s in sites],
                facecolors=colours if filled else "none",
                edgecolors=colours,
                s=16,
                zorder=3,
                linewidths=1,
            )
    panel(axes[4], s, "05    Copperhead", summary(stats["copperhead"]))
    draw(axes[4], w.surface)
    if baseline is not None:
        panel(axes[5], s, "06    V2 reference", summary(stats["v2"]))
        draw(axes[5], baseline)
    else:
        panel(
            axes[5],
            s,
            "06    Water connections",
            "Open water in teal and enclosed water in blue",
        )
        for water in w.waters:
            draw(axes[5], water.geometry, "#35949a" if water.open else "#82d1ff")
    fig.savefig(path, dpi=140)


def run(args):
    from atlas.generation.copperhead.processes.continents import (
        Controls,
        Instructions,
        Scale,
        Trace,
        world,
        region,
    )

    width, height = (x * 1000 for x in args.extent_km)
    scale = Scale(
        bounds=(0.0, 0.0, width, height),
        quality=args.quality,
        cylindrical=not args.planar,
        latitudes=None if args.planar else tuple(args.latitudes),
    )
    controls = Controls(
        **{
            k: v
            for k, v in vars(args).items()
            if k in Controls.model_fields and v is not None
        }
    )
    trace = Trace()
    start = perf_counter()
    w = world(args.seed, scale, controls, Instructions(roll=args.roll), trace)
    elapsed = perf_counter() - start
    stats = dict(
        seed=args.seed,
        roll=args.roll,
        process_seed=w.seed,
        scale=scale.model_dump(),
        controls=controls.model_dump(),
        resolution_m=scale.detail,
        copperhead=measure(w.surface, scale, elapsed),
        stages_s=trace.seconds,
        coastal_sites=list(coastal_sites(w)),
        coast_forms=Counter(r.form for m in w.land for r in m.reaches),
        origins=Counter(m.origin.kind for m in w.land),
        island_forms=Counter(s.domain.form or "declared" for s in w.islands.resolved),
        pending=len(w.islands.pending),
        family=family_summary(w),
    )
    print("Copperhead", summary(stats["copperhead"]), flush=True)
    baseline = None
    if args.compare_v2:
        baseline, seconds = reference(scale, controls, w.seed)
        stats["v2"] = measure(baseline, scale, seconds)
        print("V2", summary(stats["v2"]), flush=True)
    child = None
    if not w.coast.is_empty:
        banks = [s for s in w.islands.resolved if s.domain.bank]
        if args.focus_coast:
            choices = [
                site
                for site in stats["coastal_sites"]
                if site["kind"] == args.focus_coast
                and 0 <= site["centre"][1] <= height
                and (scale.cylindrical or 0 <= site["centre"][0] <= width)
            ]
            if not choices:
                raise SystemExit(f"No visible {args.focus_coast} on seed {args.seed}")
            target = stats["focus"] = max(choices, key=lambda site: site["span_m"])
            cx, cy = target["centre"]
            extent = min(target["span_m"], width, height)
            x, y = cx - extent / 2, min(height - extent, max(0, cy - extent / 2))
            if not scale.cylindrical:
                x = min(width - extent, max(0, x))
            bounds = (x, y, x + extent, y + extent)
        elif args.focus_island and banks:
            target = max(banks, key=lambda s: s.geometry.area)
            extent = min(3.1 * max(target.domain.radii), width, height)
            p = target.geometry.centroid
            x = min(width - extent, max(0, p.x - extent / 2))
            y = min(height - extent, max(0, p.y - extent / 2))
            bounds = (x, y, x + extent, y + extent)
            stats["focus"] = dict(
                id=str(target.id),
                form=target.domain.form,
                cut=target.domain.bank.cut_mode,
            )
        else:
            # Prefer a site whose outline could emerge at the finer scale.
            emerging = [s for s in w.islands.pending if s.radii.extent_m < scale.detail]
            sites = emerging or w.islands.pending or w.islands.resolved
            p = (
                max(sites, key=lambda s: s.radii.extent_m).centre
                if sites
                else w.coast.interpolate(0.25, normalized=True)
            )
            x = min(width * 0.9, max(0, p.x - width * 0.05))
            y = min(height * 0.9, max(0, p.y - height * 0.05))
            bounds = (x, y, x + width * 0.1, y + height * 0.1)
        started = perf_counter()
        child = region(w, scale.window(bounds), controls)
        stats["child"] = dict(
            seconds=perf_counter() - started,
            bounds=child.scale.bounds,
            detail_m=child.scale.detail,
            landmasses=len(child.land),
            family=family_summary(child, w),
            coastal_sites=list(coastal_sites(child)),
        )
    args.out.mkdir(exist_ok=True, parents=True)
    focus = (
        "-" + args.focus_coast
        if args.focus_coast
        else "-island"
        if args.focus_island
        else ""
    )
    path = (
        Path(args.out)
        / f"continents-{args.seed}-{args.quality}{focus}{'-comparison' if args.compare_v2 else ''}.png"
    )
    report = path.with_suffix(".json")
    report.write_text(json.dumps(stats, indent=2) + "\n")
    render(path, w, trace, child, stats, baseline)
    return [path, report]
