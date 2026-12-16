"""Compare atlas-chance samplers on explicit fields. See docs/process-noise.md."""

import atlas_native
import matplotlib
import rasterio
from rasterio.windows import Window

from . import native, topo

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np


def inputs(args):
    side = 40
    if args.terrain:

        def crop(ds, origin):
            x, y = origin
            if min(x, y) < 0 or x + side > ds.width or y + side > ds.height:
                raise ValueError("Choose complete 40 × 40 crops")
            tile = topo.elevation(ds, Window(x, y, side, side)).astype(float)
            if not np.isfinite(tile).all():
                raise ValueError("Choose crops without nodata")
            return tile

        if max(abs(a - b) for a, b in zip(args.reference, args.exemplar)) < side:
            raise ValueError("Choose two disjoint crops for this comparison")
        with rasterio.open(args.terrain) as ds:
            return (
                crop(ds, args.reference),
                crop(ds, args.exemplar),
                "Published terrain",
                "Elevation (m)",
            )
    y, x = np.mgrid[:side, :side]

    def folds(x, y):
        return np.sin(0.43 * y + 2 * np.sin(x / 12)) + 0.24 * np.cos(0.83 * y + x / 15)

    return folds(x, y), folds(x + 45, y + 10), "Constructed folds", "Field value"


def conditioning_sheet(reference, exemplar, title, unit, out):
    # Normalize only from data available to the sampler.
    mean, scale = exemplar.mean(), exemplar.std()
    if not scale:
        raise ValueError("The exemplar has no variation")
    target = (reference - mean) / scale
    sample = (exemplar - mean) / scale
    n = len(reference)
    y, x = np.mgrid[:n, :n]
    visible = (x < n // 3) | (x >= 2 * n // 3)
    known = np.where(visible, reference, np.nan)
    pins = (slice(2, None, 7),) * 2
    pin_map = np.full_like(reference, np.nan)
    pin_map[pins] = reference[pins]
    xy = np.column_stack((x[pins].ravel(), y[pins].ravel()))
    values = target[pins].ravel()

    def point(roll):
        return mean + scale * native.conditioned(
            x,
            y,
            (6.0, 4.0),
            0.45,
            xy,
            values,
            np.zeros_like(values),
            roll,
            basis_seed=713,
        )

    def patch(roll, levels):
        return mean + scale * native.patch_draw(sample, target, visible, roll, levels)

    point_a, point_b = point(42), point(713)
    patch_a, patch_b = patch(42, 3), patch(713, 3)
    rows = [
        [
            (reference, "Held-out reference"),
            (pin_map, f"{len(values)} observed heights"),
            (point_a, "Gaussian draw · 42"),
            (point_b, "Gaussian draw · 713"),
        ],
        [
            (exemplar, "Separate exemplar crop"),
            (known, "Observed flanks"),
            (patch_a, "Patch synthesis · 42"),
            (patch_b, "Patch synthesis · 713"),
        ],
    ]
    cmap = plt.colormaps["cividis"].copy()
    cmap.set_bad("#36393e")
    lo, hi = min(reference.min(), exemplar.min()), max(reference.max(), exemplar.max())
    fig, axes = plt.subplots(2, 4, figsize=(13, 7.1), layout="constrained")
    for axes_row, row in zip(axes, rows):
        for ax, (values, name) in zip(axes_row, row):
            img = ax.imshow(
                values, cmap=cmap, vmin=lo, vmax=hi, interpolation="nearest"
            )
            ax.set_title(name, fontsize=11, loc="left", weight="bold")
            ax.set_xticks([])
            ax.set_yticks([])
    axes[0, 0].set_ylabel("Point conditioning", fontsize=12)
    axes[1, 0].set_ylabel("Exemplar conditioning", fontsize=12)
    fig.colorbar(img, ax=axes.ravel().tolist(), shrink=0.72, label=unit, extend="both")
    fig.suptitle(
        f"{title}  |  Two rolls of the same constraints", fontsize=17, weight="bold"
    )
    fig.savefig(out / "conditioning.png", dpi=145)
    plt.close(fig)
    missing = np.isnan(known)

    def gap_mae(draw):
        return np.abs(draw - reference)[missing].mean()

    print(
        f"Roll 42 mean absolute error in the hidden strip ({unit}): "
        f"single scale {gap_mae(patch(42, 1)):.3g}, pyramid {gap_mae(patch_a):.3g}"
    )
    print(
        f"Point maximum pin error {np.abs((point_a - pin_map)[np.isfinite(pin_map)]).max():.3g}; "
        f"patch maximum pin error {np.abs((patch_a - known)[~missing]).max():.3g}; "
        f"mean difference between patch rolls in the gap {np.abs(patch_a - patch_b)[missing].mean():.3g} ({unit})."
    )


def dynamics_sheet(data, out):
    from matplotlib.colors import LogNorm

    def tile(values):
        side = int(np.sqrt(len(values)))
        return np.asarray(values).reshape(side, side)

    fig, axes = plt.subplots(3, 3, figsize=(10, 10), layout="constrained")
    for ax, values, label in zip(
        axes[0], data["controls"], ["Temperature", "Moisture", "Eastward slope"]
    ):
        ax.imshow(tile(values), cmap="coolwarm", vmin=-1, vmax=1, origin="lower")
        ax.set_title(label + " input", loc="left")
    panels = [
        "Constant coefficients",
        "All three datasets",
        "Temperature removed",
        "Moisture removed",
        "Slope removed",
    ]
    maps = [tile(f) for f in data["cubics"]]
    for ax, label, values in zip([axes[1, 0], axes[1, 1], *axes[2]], panels, maps):
        ax.imshow(values, cmap="magma", norm=LogNorm(1, 65, clip=True), origin="lower")
        ax.set_title(label, loc="left")
    ax = axes[1, 2]
    ax.imshow(
        tile(data["cascade"]), cmap="Blues", norm=LogNorm(0.06, 4), origin="lower"
    )
    ax.set_title("Rainfall cascade · same inputs", loc="left")
    for ax in axes.flat:
        ax.set_axis_off()
    fig.suptitle(
        "Three fields inside a cubic recurrence\nDark = early escape · pale yellow = still bounded after 64 iterations",
        fontsize=15,
    )
    fig.savefig(out / "fractal-inputs.png", dpi=150)
    plt.close(fig)
    for i, name in enumerate(panels[2:], start=2):
        print(
            f"{name}: finite-budget membership changed at {((maps[1] == 65) != (maps[i] == 65)).mean():.1%} of pixels"
        )

    fig = plt.figure(figsize=(10, 8), layout="constrained")
    axes = fig.add_gridspec(3, 3, height_ratios=[1, 1, 0.3])

    def panel(r, c, name):
        ax = fig.add_subplot(axes[r, c])
        ax.set_title(name, loc="left")
        ax.set_xticks([])
        ax.set_yticks([])
        return ax

    panel(0, 0, "Mandelbrot").imshow(
        tile(data["mandelbrot"]), cmap="magma", norm=LogNorm(1, 81)
    )
    for column, key, title in [
        (1, "fern", "Barnsley fern · affine IFS"),
        (2, "curve", "3∶4 Lissajous curve"),
    ]:
        ax = panel(0, column, title)
        x, y = np.asarray(data[key]).T
        if key == "fern":
            ax.scatter(x, y, s=0.18, color="#236947", linewidths=0)
        else:
            ax.plot(x, y, color="#883d4e")
        ax.set_aspect("equal")
    for i, (values, name) in enumerate(
        zip(data["spectra"], ["White · β = 0", "Pink · β = 1", "Brown · β = 2"])
    ):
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
    ax.imshow(
        [data["schedule"]],
        cmap="tab20",
        vmin=0,
        vmax=11,
        aspect="auto",
        interpolation="nearest",
    )
    ax.set_yticks([])
    ax.set_xlabel("Output frame (colour identifies the reused source frame)")
    ax.set_title("FreeNoise · 12 source frames, shuffled four at a time", loc="left")
    fig.savefig(out / "noise-and-dynamics.png", dpi=150)
    plt.close(fig)


def render(args):
    reference, exemplar, title, unit = inputs(args)
    args.out.mkdir(parents=True, exist_ok=True)
    conditioning_sheet(reference, exemplar, title, unit, args.out)
    return [args.out / "conditioning.png"]


def dynamics_data(side=180, seed=42):
    """Evaluate five input combinations against the same grid of complex coordinates."""
    stream = "conditional gallery"
    shape = (side, side)
    y, x = np.indices(shape, dtype=float)
    height = 24 * np.sin((x + 0.35 * y) / 24)
    padded = np.pad(height, ((0, 0), (1, 1)), mode="edge")
    slope = (padded[:, 2:] - padded[:, :-2]) / 2
    temperature = (y - side / 2) / (side / 2)
    moisture = np.cos((0.7 * x - y) / 39)
    axis = 3.1 * ((np.arange(side) + 0.5) / side - 0.5)

    def buf(values):
        return memoryview(values.ravel())

    def values(data):
        return np.frombuffer(data, dtype=np.float64)

    def cubic(t, m, s):
        coefficients = [
            buf(-0.32 + t * 0.36 * temperature),
            buf(0.48 + m * 0.40 * moisture),
            buf(-0.25 + s * 0.78 * slope),
        ]
        return values(
            atlas_native.escape_grid(shape, buf(axis), buf(axis), 64, coefficients)
        )

    branches = [
        (((0.0, 0.0), (0.0, 0.16)), (0.0, 0.0), 1.0),
        (((0.85, 0.04), (-0.04, 0.85)), (0.0, 1.6), 85.0),
        (((0.2, -0.26), (0.23, 0.22)), (0.0, 1.6), 7.0),
        (((-0.15, 0.28), (0.26, 0.24)), (0.0, 0.44), 7.0),
    ]
    return {
        "controls": [a.ravel() for a in (temperature, moisture, slope)],
        "cubics": [
            cubic(*mask)
            for mask in ((0, 0, 0), (1, 1, 1), (0, 1, 1), (1, 0, 1), (1, 1, 0))
        ],
        "cascade": values(
            atlas_native.cascade_grid(
                seed,
                stream,
                shape,
                (64, 7),
                (
                    buf(1 + 0.45 * moisture),
                    buf(0.32 + 0.18 * temperature + 0.1 * slope),
                ),
            )
        ),
        "mandelbrot": values(
            atlas_native.escape_grid(shape, buf(axis - 0.55), buf(axis), 80, [])
        ),
        "fern": values(
            atlas_native.affine_orbit(seed, stream, branches, 40, 11000)
        ).reshape(-1, 2),
        "curve": values(
            atlas_native.harmonic_curve(
                (3.0, 4.0), (0.4, 0.0), buf(np.linspace(0, 1, 751))
            )
        ).reshape(-1, 2),
        "spectra": [
            values(atlas_native.spectrum(seed, side, beta, stream))
            for beta in (0, 1, 2)
        ],
        "schedule": atlas_native.noise_schedule(seed, stream, 48, 12, 4),
    }


def dynamics(out):
    out.mkdir(parents=True, exist_ok=True)
    dynamics_sheet(dynamics_data(), out)
    return [out / "fractal-inputs.png", out / "noise-and-dynamics.png"]
