"""Render the atlas-chance Rust examples on explicit fields. See docs/process-noise.md."""
import argparse
import json
import subprocess
from pathlib import Path

import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np


def inputs(args):
    side = 40
    if args.terrain:
        import tifffile
        raster = tifffile.imread(args.terrain)
        height = raster[0] if raster.ndim == 3 else raster
        def crop(origin):
            x, y = origin
            tile = np.asarray(height[y:y + side, x:x + side], dtype=float)
            if tile.shape != (side, side) or not np.isfinite(tile).all():
                raise ValueError("Choose two complete, finite 40 × 40 crops")
            return tile
        if max(abs(a - b) for a, b in zip(args.reference, args.exemplar)) < side:
            raise ValueError("Choose two disjoint crops for this comparison")
        return crop(args.reference), crop(args.exemplar), "Published terrain", "Elevation (m)"
    y, x = np.mgrid[:side, :side]
    def folds(x, y):
        return np.sin(0.43 * y + 2 * np.sin(x / 12)) + 0.24 * np.cos(0.83 * y + x / 15)
    return folds(x, y), folds(x + 45, y + 10), "Constructed folds", "Field value"


def field_sheet(fields, out):
    panels = [("gradient", "Gradient", "unit-gradient lattice"),
              ("fbm", "Fractal", "roughness across seven octaves"),
              ("ridges", "Ridged fractal", "same seed and octave spacings"),
              ("cells", "Cell boundaries", "F₂ − F₁, in map units"),
              ("oriented", "Oriented Gabor", "bearing and wavelength vary by location"),
              ("intensity", "Poisson events", "events drawn from the intensity beneath")]
    fig, axes = plt.subplots(2, 3, figsize=(10.8, 7.8), layout="constrained")
    for ax, (key, title, detail) in zip(axes.flat, panels):
        data = np.asarray(fields[key]).reshape(112, 112)
        img = ax.imshow(data, cmap="cividis", interpolation="nearest", origin="lower")
        if key == "intensity":
            points = np.asarray(fields["events"])
            ax.scatter(points[:, 0], points[:, 1], s=6, c="#ef7850", edgecolors="black", linewidths=0.25)
        ax.set_title(title, loc="left", weight="bold")
        ax.set_xlabel(detail, fontsize=9)
        ax.set_xticks([])
        ax.set_yticks([])
        fig.colorbar(img, ax=ax, shrink=0.72, pad=0.025)
    fig.suptitle("Process primitives on the same 112 × 112 frame", fontsize=17, weight="bold")
    fig.savefig(out / "fields.png", dpi=145)
    plt.close(fig)


def conditioning_sheet(reference, exemplar, result, mean, scale, title, unit, out):
    n = reference.shape[0]
    decode = lambda v: np.asarray(v, dtype=float).reshape(n, n) * scale + mean
    pins = np.asarray(result["pins"], dtype=int)
    pin_map = np.full(reference.shape, np.nan)
    pin_map[pins[:, 1], pins[:, 0]] = reference[pins[:, 1], pins[:, 0]]
    point_a, point_b = map(decode, result["point_draws"])
    known = decode(result["known"])
    patch_a, patch_b = map(decode, result["patch_draws"])
    rows = [
        [(reference, "Held-out reference"), (pin_map, f"{len(pins)} observed heights"),
         (point_a, "Gaussian draw · 42"), (point_b, "Gaussian draw · 713")],
        [(exemplar, "Separate exemplar crop"), (known, "Observed flanks"),
         (patch_a, "Patch synthesis · 42"), (patch_b, "Patch synthesis · 713")],
    ]
    cmap = plt.colormaps["cividis"].copy()
    cmap.set_bad("#36393e")
    lo, hi = min(reference.min(), exemplar.min()), max(reference.max(), exemplar.max())
    fig, axes = plt.subplots(2, 4, figsize=(13, 7.1), layout="constrained")
    for axes_row, row in zip(axes, rows):
        for ax, (values, name) in zip(axes_row, row):
            img = ax.imshow(values, cmap=cmap, vmin=lo, vmax=hi, interpolation="nearest")
            ax.set_title(name, fontsize=11, loc="left", weight="bold")
            ax.set_xticks([])
            ax.set_yticks([])
    axes[0, 0].set_ylabel("Point conditioning", fontsize=12)
    axes[1, 0].set_ylabel("Exemplar conditioning", fontsize=12)
    fig.colorbar(img, ax=axes.ravel().tolist(), shrink=0.72, label=unit, extend="both")
    fig.suptitle(f"{title}  |  Two rolls of the same constraints", fontsize=17, weight="bold")
    fig.savefig(out / "conditioning.png", dpi=145)
    plt.close(fig)
    missing = np.isnan(known)
    gap_mae = lambda draw: np.abs(draw - reference)[missing].mean()
    print(f"Roll 42 mean absolute error in the hidden strip ({unit}): "
          f"single scale {gap_mae(decode(result['single'])):.3g}, pyramid {gap_mae(patch_a):.3g}")
    print(f"Point maximum pin error {np.abs((point_a - pin_map)[np.isfinite(pin_map)]).max():.3g}; "
          f"patch maximum pin error {np.abs((patch_a - known)[~missing]).max():.3g}; "
          f"mean difference between patch rolls in the gap {np.abs(patch_a - patch_b)[missing].mean():.3g} ({unit}).")


def dynamics_sheet(data, out):
    from matplotlib.colors import LogNorm
    def tile(values):
        side = int(np.sqrt(len(values)))
        return np.asarray(values).reshape(side, side)

    fig, axes = plt.subplots(3, 3, figsize=(10, 10), layout="constrained")
    for ax, values, label in zip(axes[0], data["controls"], ["Temperature", "Moisture", "Eastward slope"]):
        ax.imshow(tile(values), cmap="coolwarm", vmin=-1, vmax=1, origin="lower")
        ax.set_title(label + " input", loc="left")
    panels = ["Constant coefficients", "All three datasets", "Temperature removed",
              "Moisture removed", "Slope removed"]
    maps = [tile(f) for f in data["cubics"]]
    for ax, label, values in zip([axes[1, 0], axes[1, 1], *axes[2]], panels, maps):
        ax.imshow(values, cmap="magma", norm=LogNorm(1, 65, clip=True), origin="lower")
        ax.set_title(label, loc="left")
    ax = axes[1, 2]
    ax.imshow(tile(data["cascade"]), cmap="Blues", norm=LogNorm(0.06, 4), origin="lower")
    ax.set_title("Rainfall cascade · same inputs", loc="left")
    for ax in axes.flat:
        ax.set_axis_off()
    fig.suptitle("Three fields inside a cubic recurrence\nDark = early escape · pale yellow = still bounded after 64 iterations", fontsize=15)
    fig.savefig(out / "fractal-inputs.png", dpi=150)
    plt.close(fig)
    for i, name in enumerate(panels[2:], start=2):
        print(f"{name}: finite-budget membership changed at {((maps[1] == 65) != (maps[i] == 65)).mean():.1%} of pixels")

    fig = plt.figure(figsize=(10, 8), layout="constrained")
    axes = fig.add_gridspec(3, 3, height_ratios=[1, 1, 0.3])
    def panel(r, c, name):
        ax = fig.add_subplot(axes[r, c])
        ax.set_title(name, loc="left")
        ax.set_xticks([])
        ax.set_yticks([])
        return ax
    panel(0, 0, "Mandelbrot").imshow(tile(data["mandelbrot"]), cmap="magma", norm=LogNorm(1, 81))
    for column, key, title in [(1, "fern", "Barnsley fern · affine IFS"), (2, "curve", "3∶4 Lissajous curve")]:
        ax = panel(0, column, title)
        x, y = np.asarray(data[key]).T
        if key == "fern":
            ax.scatter(x, y, s=0.18, color="#236947", linewidths=0)
        else:
            ax.plot(x, y, color="#883d4e")
        ax.set_aspect("equal")
    for i, (values, name) in enumerate(zip(data["spectra"], ["White · β = 0", "Pink · β = 1", "Brown · β = 2"])):
        sample = tile(values)
        ax = panel(1, i, name)
        ax.imshow(sample, cmap="gray", vmin=-2.5, vmax=2.5)
        freq = np.fft.fftfreq(len(sample)) * len(sample)
        radius = np.rint(np.hypot(freq[:, None], freq)).astype(int).ravel()
        power = np.abs(np.fft.fft2(sample)).ravel() ** 2
        k = np.arange(4, len(sample) // 3)
        radial_mean = np.bincount(radius, weights=power)[k] / np.bincount(radius)[k]
        beta = -np.polyfit(np.log(k), np.log(radial_mean), 1)[0]
        ax.set_xlabel(f"Measured β = {beta:.2f}")
        print(f"{name}: measured spatial power exponent {beta:.2f}")
    ax = fig.add_subplot(axes[2, :])
    ax.imshow([data["schedule"]], cmap="tab20", vmin=0, vmax=11, aspect="auto", interpolation="nearest")
    ax.set_yticks([])
    ax.set_xlabel("Output frame (colour identifies the reused source frame)")
    ax.set_title("FreeNoise · 12 source frames, shuffled four at a time", loc="left")
    fig.savefig(out / "noise-and-dynamics.png", dpi=150)
    plt.close(fig)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--terrain", type=Path, help="published elevation TIFF, value band first")
    parser.add_argument("--reference", type=int, nargs=2, default=(288, 136), metavar=("X", "Y"))
    parser.add_argument("--exemplar", type=int, nargs=2, default=(152, 136), metavar=("X", "Y"))
    parser.add_argument("--out", type=Path, default=Path(".artifacts/noise-gallery"))
    args = parser.parse_args()
    reference, exemplar, title, unit = inputs(args)
    # Normalize only from data available to the sampler.
    mean, scale = exemplar.mean(), exemplar.std()
    if scale == 0:
        raise ValueError("The exemplar has no variation")
    payload = {"width": len(reference), "reference": ((reference - mean) / scale).ravel().tolist(),
               "exemplar": ((exemplar - mean) / scale).ravel().tolist()}
    root = Path(__file__).resolve().parents[1]
    run = subprocess.run(["cargo", "+stable", "run", "--quiet", "--release", "-p", "atlas-chance",
                          "--example", "field_gallery"], cwd=root, input=json.dumps(payload), text=True,
                         stdout=subprocess.PIPE, check=True)
    result = json.loads(run.stdout)
    args.out.mkdir(parents=True, exist_ok=True)
    field_sheet(result["fields"], args.out)
    dynamics_sheet(result["dynamics"], args.out)
    conditioning_sheet(reference, exemplar, result["conditioned"], mean, scale, title, unit, args.out)


if __name__ == "__main__":
    main()
