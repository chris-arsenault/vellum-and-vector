"""Controlled landform studies and measurements on a live native draft."""

import json
from pathlib import Path

import atlas_native
import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np
from scipy import signal, stats

from . import images, native

AXES = ("hardness", "diffusion", "incision_m")
SPACING_M = 100.0


def _rank(x, y):
    if len(x) < 3 or np.ptp(x) == 0 or np.ptp(y) == 0:
        return None
    return float(stats.spearmanr(x, y).statistic)


def _formation(seed):
    # Same triangular ridge for every run. Vary the fine relief by named native seed.
    y, x = np.mgrid[-48:49, -64:65] * SPACING_M
    grade = np.maximum(0.0, 1 - np.abs(x) / 5200.0)
    noise = native.fractal2d(
        x, y, seed, wavelength=1600.0, octaves=4, pixel_span=SPACING_M
    )
    return grade * (800.0 + 100.0 * noise), x[0]


def _erode(h, controls):
    strength, diffusion, incision = controls
    return native.incise(h, np.full_like(h, strength), incision, diffusion)


def _metrics(h, z, area):
    change = h - z
    frequency, power = signal.periodogram(z, fs=1 / SPACING_M, axis=0)
    spectrum = power.mean(axis=1)
    return {
        "mean_loss_m": float(change.mean()),
        "peak_loss_m": float(change.max()),
        "relief_m": float(np.ptp(z)),
        "area_loss_rank": _rank(area.ravel(), change.ravel()),
        "dominant_along_ridge_wavelength_m": (
            float(1 / frequency[1 + np.argmax(spectrum[1:])])
            if spectrum[1:].any()
            else None
        ),
    }


def _comparison(out, low, high, distance, initial, labels):
    fig, axes = plt.subplots(1, 3, figsize=(14, 4), layout="constrained")
    vmax = max(float(np.max(initial - z)) for z in (low, high))
    vmin = min(float(np.min(initial - z)) for z in (low, high))
    for ax, z, label in zip(axes[:2], (low, high), labels):
        pixels = plt.get_cmap("inferno")(
            plt.Normalize(vmin, vmax)(initial - z), bytes=True
        )
        ax.imshow(pixels)
        ax.set_title(f"Height loss · hardness {label:g}")
        ax.set_axis_off()
    for z, label in zip(
        (initial, low, high), ("Initial", *[f"Hardness {v:g}" for v in labels])
    ):
        axes[2].plot(distance, z[len(z) // 2], label=label)
    axes[2].set(xlabel="Across ridge (m)", ylabel="Elevation (m)")
    axes[2].legend()
    fig.colorbar(
        plt.cm.ScalarMappable(plt.Normalize(vmin, vmax), "inferno"),
        ax=axes[:2],
        label="Loss (m)",
        shrink=0.65,
    )
    fig.savefig(out / "sections.png", dpi=140)
    plt.close(fig)
    # Render the same quantity on one color scale, then use the shared pixel diagnostics.
    paths = [out / "soft.png", out / "hard.png"]
    for path, z in zip(paths, (low, high)):
        plt.imsave(path, initial - z, cmap="gray", vmin=vmin, vmax=vmax)
    return [out / "sections.png", *images.inspect_image(paths[0], out, paths[1])]


def study(out: Path, revision: str, seeds, samples, design_seed, ranges):
    bounds = np.asarray(ranges, float)
    if samples < 3 or not seeds or len(set(seeds)) != len(seeds):
        raise ValueError(
            "Use at least three design points and distinct formation seeds"
        )
    if (
        bounds.shape != (3, 2)
        or not np.isfinite(bounds).all()
        or (bounds[:, 0] < 0).any()
        or (bounds[:, 1] <= bounds[:, 0]).any()
        or bounds[0, 1] > 1
        or bounds[1, 1] > 1
    ):
        raise ValueError(
            "Expected increasing non-negative ranges. Hardness and diffusion lie in [0,1]"
        )
    out.mkdir(parents=True, exist_ok=True)
    design = stats.qmc.LatinHypercube(d=3, seed=design_seed).random(samples)
    settings = stats.qmc.scale(design, *bounds.T)
    rows = []
    matched = []
    summary = []
    for seed in seeds:
        h, x = _formation(seed)
        losses = []
        for i, values in enumerate(settings):
            z, area = _erode(h, values)
            metrics = _metrics(h, z, area)
            losses.append(metrics["mean_loss_m"])
            rows.append(
                dict(seed=seed, design_point=i, **dict(zip(AXES, values)), **metrics)
            )
        summary.append(
            {
                "seed": seed,
                "mean_loss_m": float(np.mean(losses)),
                "spearman": {
                    key: _rank(col, losses) for key, col in zip(AXES, settings.T)
                },
            }
        )
        _, diffusion, incision = bounds.mean(axis=1)
        low, high = (
            _erode(h, (strength, diffusion, incision))[0] for strength in bounds[0]
        )
        if not matched:
            panels = _comparison(out, low, high, x, h, bounds[0])
        matched.append(
            {"seed": seed, "soft_minus_hard_loss_m": float((high - low).mean())}
        )
    effects = [m["soft_minus_hard_loss_m"] for m in matched]
    report = {
        "revision": revision,
        "design_seed": design_seed,
        "samples": samples,
        "ranges": dict(zip(AXES, ranges)),
        "spacing_m": SPACING_M,
        "iterations": 8,
        "seeds": seeds,
        "rows": rows,
        "per_seed": summary,
        "hardness_pairs": matched,
        "mean_effect_m": float(np.mean(effects)),
        "std_effect_m": float(np.std(effects)),
        "panel_seed": seeds[0],
    }
    path = out / "study.json"
    path.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    return [path, *panels]


def line_metrics(xy, heights):
    """Geometry and channel drops in station order, in metres."""
    xy = np.asarray(xy, float)
    h = np.asarray(heights, float)
    if xy.shape != (h.size, 2) or h.ndim != 1 or h.size < 2:
        raise ValueError("Supply an ordered polyline and its elevations")
    steps = np.linalg.norm(np.diff(xy, axis=0), axis=1)
    if not np.isfinite(steps).all() or not steps.any():
        raise ValueError("Expected a finite line of positive length")
    keep = np.r_[True, steps > 0]
    arc = np.r_[0.0, steps.cumsum()][keep]
    h = h[keep]
    windows = np.column_stack((arc[:-1], arc[1:]))
    drops = atlas_native.profile_drops(
        native._buffer(arc), native._buffer(h), native._buffer(windows)
    )
    chord = np.linalg.norm(xy[-1] - xy[0])
    return {
        "length_m": float(arc[-1]),
        "sinuosity": float(arc[-1] / chord) if chord else None,
        "station_m": arc.tolist(),
        "height_m": h.tolist(),
        "net_drop_m": float(h[0] - h[-1]),
        "segment_drop_m": np.frombuffer(drops).tolist(),
    }


def climate_metrics(values):
    temp, rain = values.T
    return {
        "temperature_c": temp.tolist(),
        "annual_mm": rain.tolist(),
        "temperature_rain_rank": _rank(temp, rain),
    }


def products(
    drafts: atlas_native.Drafts, candidate: str, xy: np.ndarray, fidelity_m=0.0
):
    """Summarize a transect, available climate and the longest native river part."""
    xy = np.asarray(xy, float)
    raw = drafts.river_paths(candidate)
    network = None
    longest = None
    if raw is not None:
        parts = np.frombuffer(raw[0], dtype=np.int64).reshape(-1, 4)
        vertices = np.frombuffer(raw[1]).reshape(-1, 2)
        network = {
            "reaches": len(np.unique(parts[:, 0])),
            "parts": len(parts),
            "connected_reaches": len(np.unique(parts[parts[:, 1] >= 0, 0])),
        }
        lengths = [
            np.linalg.norm(np.diff(vertices[i:j], axis=0), axis=1).sum()
            for _, _, i, j in parts
        ]
        if lengths and max(lengths) > 0:
            ref, downstream, start, end = parts[np.argmax(lengths)]
            longest = vertices[start:end]
            network.update(
                reach_index=int(ref),
                downstream=int(downstream) if downstream >= 0 else None,
            )
    points = xy if longest is None else np.vstack((xy, longest))
    z = native.heights(drafts, candidate, points, fidelity_m)
    if longest is not None:
        network["longest_part"] = line_metrics(longest, z[len(xy) :])
    climate = drafts.climate_at(candidate, native._buffer(xy))
    return {
        "xy_m": xy.tolist(),
        "fidelity_m": fidelity_m,
        "transect": line_metrics(xy, z[: len(xy)]),
        "rivers": network,
        "climate": None
        if climate is None
        else climate_metrics(np.frombuffer(climate).reshape(-1, 2)),
    }
