"""Python equivalents of atlas-chance spatial field, spectral, cascade, and conditioning primitives.

Replaces compiling `cargo run -p atlas-chance --example field_gallery` for noise experimentation.
"""
from __future__ import annotations

from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
import numpy as np

from . import native
from .sheets import BG


def power_spectrum_tile(n: int, beta: float, seed: int) -> np.ndarray:
    """Periodic n x n Gaussian tile with radial power |f|^(-beta) and unit variance."""
    rng = np.random.default_rng(seed)
    fx = np.fft.fftfreq(n) * n
    fy = np.fft.fftfreq(n) * n
    r = np.hypot(fx[None, :], fy[:, None])
    r[0, 0] = 1.0
    amp = r ** (-0.5 * beta)
    amp[0, 0] = 0.0
    z = rng.standard_normal((n, n)) + 1j * rng.standard_normal((n, n))
    field = np.fft.ifft2(z * amp).real
    std = float(field.std())
    return field / (std + 1e-12)


def lognormal_cascade(mean_field: np.ndarray, loadings: list[np.ndarray | float], seed: int) -> np.ndarray:
    """Dyadic multiplicative lognormal cascade preserving expected mean E[exp(sZ - s^2/2)] = 1."""
    H, W = mean_field.shape
    out = np.maximum(np.asarray(mean_field, dtype=np.float64), 0.0).copy()
    rng = np.random.default_rng(seed)
    for lvl, s_spec in enumerate(loadings):
        cells = 2 ** (lvl + 1)
        z_coarse = rng.standard_normal((cells, cells))
        yi = np.minimum((np.arange(H) * cells) // H, cells - 1)
        xi = np.minimum((np.arange(W) * cells) // W, cells - 1)
        z = z_coarse[yi[:, None], xi[None, :]]
        s = np.broadcast_to(s_spec, (H, W))
        out *= np.exp(s * z - 0.5 * s * s)
    return out


def gaussian_conditioned(xs: np.ndarray, ys: np.ndarray, corr_lengths: tuple[float, float],
                         bearing: float, pin_xy: np.ndarray, pin_val: np.ndarray,
                         pin_err: np.ndarray, seed: int, modes: int = 128) -> np.ndarray:
    """Anisotropic squared-exponential GP via Random Fourier Features + pathwise Cholesky conditioning."""
    rng = np.random.default_rng(seed)
    lx, ly = corr_lengths
    c, s = np.cos(bearing), np.sin(bearing)
    w_local = rng.standard_normal((modes, 2)) / np.array([lx, ly])[None, :]
    wx = c * w_local[:, 0] - s * w_local[:, 1]
    wy = s * w_local[:, 0] + c * w_local[:, 1]
    phases = rng.uniform(0.0, 2.0 * np.pi, modes)
    weights = rng.standard_normal(modes) * np.sqrt(2.0 / modes)

    def eval_prior(px: np.ndarray, py: np.ndarray) -> np.ndarray:
        proj = px[..., None] * wx + py[..., None] * wy + phases
        return np.cos(proj) @ weights

    def kernel(ax: np.ndarray, ay: np.ndarray, bx: np.ndarray, by: np.ndarray) -> np.ndarray:
        dx = ax[:, None] - bx[None, :]
        dy = ay[:, None] - by[None, :]
        # Exact covariance of the finite RFF basis: mean_m cos(w_m . (x - y))
        proj = dx[..., None] * wx + dy[..., None] * wy
        return np.cos(proj).mean(axis=-1)

    prior = eval_prior(xs, ys)
    if len(pin_xy) == 0:
        return prior
    px, py = pin_xy[:, 0], pin_xy[:, 1]
    Kxx = kernel(px, py, px, py) + np.diag(np.maximum(pin_err ** 2, 1e-9))
    eps = rng.standard_normal(len(pin_val)) * pin_err
    residual = pin_val - eval_prior(px, py) - eps
    alpha = np.linalg.solve(Kxx, residual)
    Kqx = kernel(xs.ravel(), ys.ravel(), px, py)
    return prior + (Kqx @ alpha).reshape(xs.shape)


def poisson_thin_points(intensity: np.ndarray, bounds: tuple[float, float, float, float],
                        seed: int) -> np.ndarray:
    """Inhomogeneous 2D Poisson point process via Lewis-Shedler thinning."""
    rng = np.random.default_rng(seed)
    x0, y0, x1, y1 = bounds
    lam_max = float(np.max(intensity))
    if lam_max <= 0.0:
        return np.zeros((0, 2))
    area = (x1 - x0) * (y1 - y0)
    n_cand = rng.poisson(lam_max * area)
    if n_cand == 0:
        return np.zeros((0, 2))
    H, W = intensity.shape
    xs = rng.uniform(x0, x1, n_cand)
    ys = rng.uniform(y0, y1, n_cand)
    ix = np.clip(((xs - x0) / max(x1 - x0, 1e-9) * (W - 1)).round().astype(int), 0, W - 1)
    iy = np.clip(((ys - y0) / max(y1 - y0, 1e-9) * (H - 1)).round().astype(int), 0, H - 1)
    keep = rng.uniform(0.0, lam_max, n_cand) < intensity[iy, ix]
    return np.c_[xs[keep], ys[keep]]


def render_field_gallery(out_dir: Path, seed: int = 42) -> list[Path]:
    """Pure-Python replacement for `scripts/noise-gallery.py` + `atlas-chance --example field_gallery`."""
    out_dir.mkdir(parents=True, exist_ok=True)
    n = 160
    lin = np.linspace(0.0, 100.0, n)
    X, Y = np.meshgrid(lin, lin)

    grad = native.fractal2d(X, Y, seed, wavelength=26.0, octaves=1, mode="fbm")
    fbm = native.fractal2d(X, Y, seed, wavelength=32.0, octaves=7, hurst=0.82, mode="fbm")
    ridges = native.fractal2d(X, Y, seed, wavelength=32.0, octaves=7, hurst=0.85, mode="ridged")
    f1, f2 = native.worley2d(X, Y, seed + 3, spacing=18.0)
    cells = f2 - f1
    bearing = 0.55 * np.sin(X / 22.0) + 0.3 * np.cos(Y / 30.0)
    wl = 8.5 + 3.0 * np.sin(Y / 28.0)
    gabor = native.gabor2d((n, n), (0.0, 0.0, 100.0, 100.0), seed + 5, sigma=11.0,
                           bearing=bearing, wavelength=wl)
    cascade = lognormal_cascade(0.5 + 0.5 * (fbm - fbm.min()) / (np.ptp(fbm) + 1e-9),
                                [0.22, 0.24, 0.25, 0.20], seed + 9)
    pts = poisson_thin_points(cascade * 0.08, (0.0, 0.0, 100.0, 100.0), seed + 11)

    # Sheet 1: Spatial primitives
    fig, axs = plt.subplots(2, 3, figsize=(13.5, 9.0), facecolor=BG)
    panels = [
        (grad, "1 Gradient basis", "cividis"),
        (fbm, "2 Multi-octave fBm", "cividis"),
        (ridges, "3 Signal-weighted Ridges", "magma"),
        (cells, "4 Worley F2 - F1 divides", "cividis"),
        (gabor, "5 Spatially-oriented Gabor", "coolwarm"),
        (cascade, "6 Lognormal cascade + Poisson thinning", "Blues"),
    ]
    for idx, (ax, (arr, title, cm)) in enumerate(zip(axs.ravel(), panels)):
        ax.imshow(arr, cmap=cm, origin="lower", extent=(0, 100, 0, 100))
        if idx == 5 and len(pts):
            ax.scatter(pts[:, 0], pts[:, 1], s=7, c="#ff8c42", edgecolors="#111", linewidths=0.3)
        ax.set_title(title, color="#eee", loc="left", fontsize=11)
        ax.set_axis_off()
    fig.suptitle(f"noise_lab · Pure Python/C spatial field primitives (seed {seed})",
                 color="#fff", fontsize=14, x=0.02, ha="left")
    fig.tight_layout(rect=(0, 0, 1, 0.96))
    p1 = out_dir / "fields_primitives.png"
    fig.savefig(p1, dpi=120, facecolor=BG)
    plt.close(fig)

    # Sheet 2: Spectral & Pathwise GP conditioning
    fig, axs = plt.subplots(2, 3, figsize=(13.5, 9.0), facecolor=BG)
    for j, (beta, lbl) in enumerate([(0.0, "White (beta=0)"), (1.0, "Pink (beta=1)"), (2.0, "Brown (beta=2)")]):
        tile = power_spectrum_tile(n, beta, seed + 20)
        axs[0, j].imshow(tile, cmap="gray", vmin=-2.6, vmax=2.6, origin="lower")
        axs[0, j].set_title(f"Power spectrum · {lbl}", color="#eee", loc="left", fontsize=11)
        axs[0, j].set_axis_off()

    truth = np.sin(0.11 * Y + 1.4 * np.sin(X / 24.0)) + 0.35 * np.cos(0.18 * X)
    rng = np.random.default_rng(seed + 31)
    pin_idx = rng.choice(n * n, size=28, replace=False)
    pin_xy = np.c_[X.ravel()[pin_idx], Y.ravel()[pin_idx]]
    pin_val = truth.ravel()[pin_idx]
    pin_err = np.full(len(pin_val), 0.03)
    draw_a = gaussian_conditioned(X, Y, (18.0, 9.0), 0.35, pin_xy, pin_val, pin_err, seed + 40)
    draw_b = gaussian_conditioned(X, Y, (18.0, 9.0), 0.35, pin_xy, pin_val, pin_err, seed + 41)
    vmin, vmax = float(truth.min()), float(truth.max())
    for j, (arr, lbl) in enumerate([(truth, "Held-out reference + 28 pins"),
                                    (draw_a, "Conditioned GP draw A"),
                                    (draw_b, "Conditioned GP draw B")]):
        axs[1, j].imshow(arr, cmap="cividis", vmin=vmin, vmax=vmax, origin="lower", extent=(0, 100, 0, 100))
        axs[1, j].scatter(pin_xy[:, 0], pin_xy[:, 1], s=14, c="#ff6b6b", edgecolors="#111", linewidths=0.4)
        axs[1, j].set_title(lbl, color="#eee", loc="left", fontsize=11)
        axs[1, j].set_axis_off()
    fig.suptitle("noise_lab · Spectral power tiles & pathwise observation-conditioned draws",
                 color="#fff", fontsize=14, x=0.02, ha="left")
    fig.tight_layout(rect=(0, 0, 1, 0.96))
    p2 = out_dir / "fields_conditioning.png"
    fig.savefig(p2, dpi=120, facecolor=BG)
    plt.close(fig)
    return [p1, p2]
