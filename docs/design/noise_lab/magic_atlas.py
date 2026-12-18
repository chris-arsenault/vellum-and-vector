"""Compare the seven realized systems on the same geological samples."""

from time import perf_counter

import numpy as np

# These two display contours have no occurrence boundary. Keep them
# constant across all windows, independent of each map's brightest pixel.
FIELD_CONTOUR = 0.1
NAMES = ("Fire", "Hallowed", "Aurora", "Greenwood", "Salt", "Pressure", "Veil")
TINT = ("#ff663e", "#efaefa", "#38decf", "#a3ed50", "#ffc14d", "#5393ff", "#ff497f")
QUANTITY = (
    "energy",
    "sanctity",
    "retained",
    "vitality",
    "deposit",
    "intensity",
    "tear",
)


def replay(g, parent, effects):
    """Replay the relief pass on the same inherited terrain as production."""
    from atlas.generation.copperhead.processes.landforms import InheritedRelief, apply_relief

    inherited = None
    if parent:
        inherited = InheritedRelief(
            frozenset(s.id for s in parent.original_forms.formations),
            parent.formed.grid.step,
        )
    return apply_relief(
        g.foundation,
        g.coast.distance,
        g.original_forms.formations,
        g.magic.fire.period,
        support={},
        effects=effects,
        inherited=inherited,
    ).heights


def without_fire(g, parent):
    from atlas.generation.copperhead.processes.landforms import TerrainEffects
    from atlas.generation.copperhead.processes.magic import Protection

    protection = Protection(
        g.magic.hallowed,
        g.foundation,
        g.coast.distance,
        parent.magic.hallowed if parent else None,
    )
    return replay(g, parent, TerrainEffects(deform=protection))


def construction_effects(g, parent):
    """Marginal effect through the end of construction with the other system active."""
    from atlas.generation.copperhead.processes.landforms import TerrainEffects

    grid = g.formed.grid
    current = (
        g.before_veil.heights
        - g.aurora_change
        - g.greenwood_change
        - g.salt_change
        - g.pressure_change
    )
    hard = g.magic.fire.sample(grid, "hardening")
    fire = current - without_fire(g, parent) if hard.any() else np.zeros_like(current)
    ward = (
        current - replay(g, parent, TerrainEffects(hardening=hard))
        if g.hallowed_change.any()
        else np.zeros_like(current)
    )
    return fire, ward


def capture(g, parent, timings):
    """Retain only the measured arrays. Replay time is separate from production."""
    start = perf_counter()
    fire, ward = construction_effects(g, parent)
    grid = g.formed.grid
    m = g.magic
    motion = (
        np.hypot(g.movement.forward.east, g.movement.forward.north)
        if g.movement
        else np.zeros_like(fire)
    )
    arrays = dict(
        reference=g.before_veil.heights,
        raw=g.formed.heights,
        finished=getattr(g, "terrain", g.formed).heights,
        shore=g.coast.distance,
        crystal=m.aurora.crystal,
        motion=motion,
        opposing=m.pressure.opposition,
        loss=m.pressure.absorption,
        diverted=g.hallowed_change,
        incident=g.tectonic_m,
        brine=m.salt.sample(grid, "dissolved"),
        hard=m.fire.sample(grid, "hardening"),
    )
    meta = dict(
        seed=g.seed,
        bounds=g.land.scale.bounds,
        step=grid.step,
        centres=grid.centres,
        timings=timings,
        finished=hasattr(g, "terrain"),
        systems={},
    )
    for name, channel, effect in zip(
        NAMES,
        QUANTITY,
        (
            fire,
            ward,
            g.aurora_change,
            g.greenwood_change,
            g.salt_change,
            g.pressure_change,
            g.formed.heights - g.before_veil.heights,
        ),
        strict=True,
    ):
        layer = getattr(m, name.lower())
        info = dict(channel=channel, contour=FIELD_CONTOUR)
        if name in ("Pressure", "Aurora"):
            strength = getattr(layer, channel)
            if name == "Pressure":
                indices = np.unique(layer.arrivals.rows[:, 1])
                arrivals = [layer.sources[int(k)] for k in indices]
                a, b, c, d = g.land.scale.bounds
                info.update(
                    arriving=[str(s.id) for s in arrivals],
                    offscreen=sum(
                        not (a <= s.centre[0] <= c and b <= s.centre[1] <= d)
                        for s in arrivals
                    ),
                )
        else:
            strength = layer.sample(grid, channel)
            previous = getattr(parent.magic, name.lower()) if parent else {}
            info.update(
                ids=[str(k) for k in layer],
                carried=len(layer.keys() & previous.keys()),
                external=sum(
                    not g.land.scale.frame.covers(o.subject.centre)
                    for o in layer.values()
                ),
            )
            if layer:
                info["contour"] = next(
                    iter(layer.values())
                ).subject.domain.model.boundary
            if name == "Veil":
                from atlas.generation.copperhead.catalogues.magic.veil import FIELD_IDS

                fields = {uid: key for key, uid in FIELD_IDS.items()}
                info["causes"] = {
                    str(uid): [
                        fields.get(cause, str(cause))
                        for cause in item.subject.domain.causes
                    ]
                    for uid, item in layer.items()
                }
        arrays[name] = strength
        arrays[name + "_change"] = effect
        meta["systems"][name] = info
    meta["review_seconds"] = perf_counter() - start
    return meta, arrays


def measure(meta, a):
    """Body contours and metre-scale edits are two separate questions."""
    from itertools import combinations

    masks = {}
    edits = {}
    for name in NAMES:
        info = meta["systems"][name]
        masks[name] = a[name] >= info["contour"]
        delta = a[name + "_change"]
        edits[name] = np.abs(delta) >= 1
        info.update(
            footprint=int(masks[name].sum()),
            peak=float(a[name].max()),
            min_m=float(delta.min()),
            max_m=float(delta.max()),
            changed=int(edits[name].sum()),
            raised=int((delta >= 1).sum()),
            mean_abs_m=float(np.abs(delta).mean()),
        )
    for title, entries in (("presence", masks), ("response", edits)):
        meta[title] = {
            "multiplicity": np.bincount(
                sum(v.astype(int) for v in entries.values()).ravel(), minlength=8
            ).tolist(),
            "pairs": {
                first + " / " + second: int((entries[first] & entries[second]).sum())
                for first, second in combinations(NAMES, 2)
            },
        }
    correction = np.abs(a["finished"] - a["raw"])
    meta.update(
        cells=int(correction.size),
        land=int((a["shore"] > 0).sum()),
        raw_conflicts=int((a["raw"] * a["shore"] < 0).sum()),
        final_conflicts=int((a["finished"] * a["shore"] < 0).sum()),
        coherence_1m=int((correction >= 1).sum()),
        peak_correction_m=float(correction.max()),
        peak_motion_m=float(a["motion"].max()),
    )


def backdrop(meta, a):
    from scipy import ndimage as ndi

    from .topo import shade_elevation

    z = a["reference"]
    coloured, _ = shade_elevation(z[::-1], meta["step"], meta["step"])
    light = coloured[::-1, :, :3] @ [0.25, 0.60, 0.15]
    land = a["shore"] > 0
    shade = np.where(land[..., None], [0.112, 0.125, 0.144], [0.024, 0.052, 0.093])
    shade += light[..., None] * np.where(land, 0.43, 0.24)[..., None]
    coast = land & ~ndi.minimum_filter(land, size=3)
    shade[coast] = [0.47, 0.54, 0.58]
    return shade


def layers(meta, a):
    """One fixed opacity curve for each system across the entire review."""
    from matplotlib.colors import to_rgb

    for k, tint in zip(NAMES, TINT, strict=True):
        unit = meta["systems"][k]["contour"]
        v = np.maximum(a[k] / unit, 0.0)
        alpha = np.minimum(v**0.72 * 0.66, 1.0)
        rgb = np.array(to_rgb(tint)) + np.minimum(0.42, 0.12 * np.log1p(v))[..., None]
        yield k, np.dstack((np.minimum(rgb, 1.0), alpha))


def composite(base, stack):
    """Mix overlapping fields without letting the last one hide the others."""
    light = sum(v[:, :, :3] * v[:, :, 3:] for v in stack)
    opacity = sum(v[:, :, 3:] for v in stack)
    return np.clip(
        base * (1 - np.minimum(1.0, opacity)) + light / np.maximum(1.0, opacity**0.75),
        0.0,
        1.0,
    )


def change(z):
    # More than three orders of magnitude separate some effects.
    alpha = np.clip(np.log1p(abs(z) * 2) / np.log(201.0), 0.0, 1.0)
    return np.dstack(
        (np.where((z > 0)[..., None], [1.0, 0.42, 0.21], [0.18, 0.76, 1.0]), alpha)
    )


def sheets(title, meta, a, path):
    from . import magic
    from .sheets import plt

    bg = backdrop(meta, a)
    images = dict(layers(meta, a))
    width = meta["step"] * a["raw"].shape[1] / 1000
    height = meta["step"] * a["raw"].shape[0] / 1000
    files = []
    for effects in (False, True):
        fig, axes = plt.subplots(
            2, 4, figsize=(19, 2.85 + 9.1 * height / width), facecolor=magic.BG
        )
        h = fig.get_figheight()
        fig.subplots_adjust(
            left=0.023,
            right=0.977,
            top=1 - 1.65 / h,
            bottom=0.43 / h,
            wspace=0.04,
            hspace=1.35 / (h - 2.9),
        )
        fig.text(
            0.023, 1 - 0.41 / h, title, weight="bold", fontsize=19, color=magic.INK
        )
        caption = (
            "Elevation change    /    Orange rises, blue falls. Opacity increases logarithmically to 100 m. Percentages count cells changing by at least 1 m."
            if effects
            else "Magical presence    /    Each system has its own fixed intensity scale. Percentages show the share of the map within its comparison contour."
        )
        fig.text(0.023, 1 - 0.72 / h, caption, color=magic.MUTED, fontsize=11)
        fig.text(
            0.978,
            1 - 0.408 / h,
            f"Seed {meta['seed']}    /    {width:,.0f} × {height:,.0f} km    /    {meta['step']:,.0f} m cells",
            ha="right",
            fontsize=11,
            color=magic.INK,
        )
        for index, ax in enumerate(axes.flat):
            if index < 7:
                name = NAMES[index]
                info = meta["systems"][name]
                rgb = composite(
                    bg, [change(a[name + "_change"]) if effects else images[name]]
                )
                label = name
                if effects:
                    note = f"{info['min_m']:+,.1f} to {info['max_m']:+,.1f} m"
                else:
                    note = info["channel"].capitalize()
                count = info["changed" if effects else "footprint"]
                number = f"{100 * count / meta['cells']:.3g}%" if count else "—"
                tint = TINT[index]
            elif effects:
                z = a["finished"] - a["raw"]
                label = "Coherence" if meta["finished"] else "Before coherence"
                note = (
                    f"{z.min():+,.1f} to {z.max():+,.1f} m"
                    if meta["finished"]
                    else "Raw pass"
                )
                rgb = composite(bg, [change(z)]) if meta["finished"] else bg
                number = (
                    f"{100 * meta['coherence_1m'] / meta['cells']:.3g}%"
                    if meta["finished"]
                    else ""
                )
                tint = magic.INK
            else:
                label = "Combined"
                note = "Two or more contours"
                number = f"{100 * sum(meta['presence']['multiplicity'][2:]) / meta['cells']:.3g}%"
                rgb = composite(bg, list(images.values()))
                tint = magic.INK
            ax.imshow(rgb, origin="lower", interpolation="bilinear")
            ax.set_axis_off()
            ax.text(
                0,
                1 + 0.315 / (4.5 * height / width),
                label,
                color=tint,
                weight="bold",
                fontsize=13,
                transform=ax.transAxes,
            )
            ax.text(
                1,
                1 + 0.315 / (4.5 * height / width),
                number,
                color=magic.INK,
                fontsize=11,
                ha="right",
                transform=ax.transAxes,
            )
            ax.text(
                0,
                1 + 0.084 / (4.5 * height / width),
                note,
                color=magic.MUTED,
                fontsize=10,
                transform=ax.transAxes,
            )
        footer = (
            "Fire and Hallowed use matched construction replays. Other columns isolate their stage. Veil moves existing relief. Read each effect independently."
            if effects
            else "Background shows the ground immediately before Veil. The combined view mixes colours at overlaps. Faint tails extend beyond the comparison contours."
        )
        fig.text(0.023, 0.135 / h, footer, fontsize=9, color=magic.MUTED)
        files.append(
            magic.save(
                fig,
                path.with_stem(path.stem + ("-effects" if effects else "-presence")),
            )
        )
    return files


def materials(levels, stats, path):
    """Show material on the final grade with its original contour for comparison."""
    from atlas.generation.copperhead.catalogues.magic.salt import SALT

    from . import magic, topo
    from .sheets import plt

    fig, axes = plt.subplots(
        len(levels),
        3,
        figsize=(14, 4.35 * len(levels)),
        squeeze=False,
        facecolor=magic.BG,
    )
    fig.subplots_adjust(
        left=0.025, right=0.975, top=0.90, bottom=0.018, wspace=0.045, hspace=0.15
    )
    fig.text(
        0.026,
        0.956,
        "Material carried by Veil",
        fontsize=20,
        color=magic.INK,
        weight="bold",
    )
    fig.text(
        0.026,
        0.925,
        "Colour follows the ground. White traces the original contour. All three maps in a row use the same terrain.",
        fontsize=11,
        color=magic.MUTED,
    )
    for row, (name, g) in zip(axes, levels, strict=True):
        surface = getattr(g, "terrain", g.formed)
        grid = surface.grid
        rgb, _ = topo.shade_elevation(surface.heights[::-1], grid.step, grid.step)
        shade = rgb[::-1, :, :3] @ [0.25, 0.60, 0.15]
        bg = shade[..., None] * np.array([0.43, 0.48, 0.54]) + 0.03
        m = g.magic
        metrics = {}
        fields = (
            (
                "Salt deposit",
                m.salt.sample(grid, "deposit"),
                SALT.boundary,
                [1.0, 0.69, 0.24],
            ),
            (
                "Fire hardening",
                m.fire.sample(grid, "hardening"),
                0.1,
                [1.0, 0.32, 0.17],
            ),
            ("Aurora crystal", m.aurora.crystal, 0.1, [0.18, 0.94, 0.91]),
        )
        for ax, (label, source, level, colour) in zip(row, fields, strict=True):
            moved = g.material(source)
            before, after = source >= level, moved >= level
            metrics[label] = dict(
                contour=level,
                original=int(before.sum()),
                realized=int(after.sum()),
                shared=int((before & after).sum()),
            )
            alpha = (1 - np.exp(-moved / (2 * level)))[..., None]
            ax.imshow(bg * (1 - alpha) + colour * alpha, origin="lower")
            if before.any() and not before.all():
                ax.contour(source, [level], colors="white", linewidths=0.55)
            ax.set_axis_off()
            ax.set_title(
                f"{name}   /   {label}", loc="left", fontsize=12, color=magic.INK
            )
        stats[name]["magic"]["materials"] = metrics
    return magic.save(fig, path.with_stem(path.stem + "-materials"))


def review(levels, stats, path):
    files = []
    parent = None
    for name, g in levels:
        meta, a = capture(g, parent, stats[name]["stages"])
        measure(meta, a)
        stats[name]["magic"] = meta
        files.extend(
            sheets(name, meta, a, path.with_stem(path.stem + "-" + name.lower()))
        )
        parent = g
    files.append(materials(levels, stats, path))
    return files
