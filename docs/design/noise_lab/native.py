"""Auto-compiling ctypes wrapper around core.c (and mtn_core.c compatibility)."""
from __future__ import annotations

import ctypes
import subprocess
from pathlib import Path

import numpy as np
from scipy import ndimage as ndi

HERE = Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
BUILD_DIR = REPO_ROOT / ".artifacts" / "noise-lab"

_DPTR = np.ctypeslib.ndpointer(dtype=np.float64, flags="C_CONTIGUOUS")
_IPTR = np.ctypeslib.ndpointer(dtype=np.int32, flags="C_CONTIGUOUS")
_LPTR = np.ctypeslib.ndpointer(dtype=np.int64, flags="C_CONTIGUOUS")
_LIB: ctypes.CDLL | None = None


def _compile_if_needed(src: Path, dst: Path) -> Path:
    dst.parent.mkdir(parents=True, exist_ok=True)
    if not dst.exists() or dst.stat().st_mtime < src.stat().st_mtime:
        subprocess.run(
            ["cc", "-O3", "-march=native", "-shared", "-fPIC", str(src), "-lm", "-o", str(dst)],
            check=True,
        )
    return dst


def ensure_lib() -> ctypes.CDLL:
    global _LIB
    if _LIB is not None:
        return _LIB
    so_path = _compile_if_needed(HERE / "core.c", BUILD_DIR / "libnoiselab.so")
    # Keep docs/design/mountains/libmtn.so built from mtn_core.c as well so standalone mountains.py works.
    mtn_src = HERE.parent / "mountains" / "mtn_core.c"
    if mtn_src.exists():
        _compile_if_needed(mtn_src, mtn_src.parent / "libmtn.so")

    lib = ctypes.CDLL(str(so_path))
    lib.dla.argtypes = [
        ctypes.c_int, _DPTR, _DPTR, ctypes.c_int, _IPTR,
        ctypes.c_int, ctypes.c_int, ctypes.c_uint64, _IPTR, _IPTR,
    ]
    lib.dla.restype = ctypes.c_int
    lib.priority_flood.argtypes = [
        ctypes.c_int, ctypes.c_int, _DPTR, ctypes.c_double, _DPTR, _IPTR, _DPTR,
    ]
    lib.accumulate.argtypes = [ctypes.c_int, _LPTR, _IPTR, _DPTR]
    lib.accumulate_mfd.argtypes = [
        ctypes.c_int, ctypes.c_int, _DPTR, _IPTR, _LPTR,
        ctypes.c_double, _DPTR, _DPTR,
    ]
    lib.talus_relax.argtypes = [
        ctypes.c_int, ctypes.c_int, _DPTR, _DPTR,
        ctypes.c_double, ctypes.c_double, ctypes.c_double, ctypes.c_int,
    ]
    lib.vector_ridge_hardness.argtypes = [
        ctypes.c_int, ctypes.c_int,
        ctypes.c_double, ctypes.c_double, ctypes.c_double, ctypes.c_double,
        ctypes.c_int, _DPTR, ctypes.c_int, _DPTR,
        _DPTR, _DPTR,
        ctypes.c_double, ctypes.c_double, ctypes.c_double,
        ctypes.c_double, ctypes.c_double,
        _DPTR, _DPTR,
    ]
    lib.fractal_grid.argtypes = [
        ctypes.c_int, _DPTR, _DPTR, ctypes.c_uint64,
        ctypes.c_double, ctypes.c_int, ctypes.c_double, ctypes.c_double,
        ctypes.c_double, ctypes.c_double, ctypes.c_int, ctypes.c_double, _DPTR,
    ]
    lib.worley_grid.argtypes = [
        ctypes.c_int, _DPTR, _DPTR, ctypes.c_uint64, ctypes.c_double, _DPTR, _DPTR,
    ]
    lib.gabor_grid.argtypes = [
        ctypes.c_int, ctypes.c_int,
        ctypes.c_double, ctypes.c_double, ctypes.c_double, ctypes.c_double,
        ctypes.c_uint64, ctypes.c_double, ctypes.c_double,
        _DPTR, _DPTR, _DPTR, _DPTR,
    ]
    _LIB = lib
    return lib


def dla(n: int, stickp: np.ndarray, spawn_cdf: np.ndarray, seeds: np.ndarray,
        particles: int, max_steps: int, seed: int) -> tuple[np.ndarray, np.ndarray]:
    lib = ensure_lib()
    stick_c = np.ascontiguousarray(stickp, dtype=np.float64)
    cdf_c = np.ascontiguousarray(spawn_cdf, dtype=np.float64)
    seeds_c = np.ascontiguousarray(seeds, dtype=np.int32)
    parent = np.empty(n * n, dtype=np.int32)
    order = np.empty(n * n, dtype=np.int32)
    cnt = lib.dla(
        int(n), stick_c, cdf_c, len(seeds_c), seeds_c,
        int(particles), int(max_steps), ctypes.c_uint64(seed & 0xFFFFFFFFFFFFFFFF),
        parent, order,
    )
    return parent, order[:cnt]


def flow(h: np.ndarray, eps: float = 1e-7, mfd: bool = True, p_exp: float = 1.25) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Priority-flood depression fill + Freeman MFD (or D8) flow accumulation & slope."""
    lib = ensure_lib()
    H, W = h.shape
    hf = np.ascontiguousarray(h.ravel(), dtype=np.float64)
    filled = np.empty_like(hf)
    recv = np.empty(H * W, dtype=np.int32)
    rdist = np.empty(H * W, dtype=np.float64)
    lib.priority_flood(H, W, hf, float(eps), filled, recv, rdist)
    order = np.ascontiguousarray(np.argsort(-filled, kind="stable"), dtype=np.int64)
    area = np.ones(H * W, dtype=np.float64)
    if mfd:
        slope = np.empty(H * W, dtype=np.float64)
        lib.accumulate_mfd(H, W, filled, recv, order, float(p_exp), area, slope)
    else:
        lib.accumulate(H * W, order, recv, area)
        ok = recv >= 0
        slope = np.zeros(H * W, dtype=np.float64)
        slope[ok] = (filled[ok] - filled[recv[ok]]) / rdist[ok]
    return area.reshape(H, W), slope.reshape(H, W), filled.reshape(H, W)


def evolve_stream_power(h: np.ndarray, hardness: np.ndarray, kappa: float, diffusion: float,
                        iters: int = 8, m: float = 0.5, c: float = 0.8) -> tuple[np.ndarray, np.ndarray]:
    """Coupled hillslope diffusion + hardness-modulated stream-power channel incision."""
    cur = np.array(h, dtype=np.float64, copy=True)
    R = np.asarray(hardness, dtype=np.float64)
    for _ in range(iters):
        if diffusion > 0.0:
            cur = cur + diffusion * (ndi.gaussian_filter(cur, 1.8) - cur)
        area, slope, _ = flow(cur)
        raw_sp = (area ** m) * slope
        p995 = np.percentile(raw_sp, 99.5)
        sp = np.clip(raw_sp / (p995 + 1e-12), 0.0, 3.0)
        erosion = kappa * sp * (1.0 - c * R)
        cur = cur - (0.4 * erosion + 0.6 * ndi.gaussian_filter(erosion, 1.6))
    area, _, _ = flow(cur)
    return cur, area


def talus_relax(h: np.ndarray, hardness: np.ndarray, base_talus: float,
                hard_boost: float = 2.5, rate: float = 0.35, iters: int = 12) -> np.ndarray:
    lib = ensure_lib()
    H, W = h.shape
    out = np.ascontiguousarray(h, dtype=np.float64).copy()
    hard_c = np.ascontiguousarray(hardness, dtype=np.float64)
    lib.talus_relax(H, W, out, hard_c, float(base_talus), float(hard_boost), float(rate), int(iters))
    return out


def vector_ridge_hardness(shape: tuple[int, int], window: tuple[float, float, float, float],
                          segs_world: np.ndarray, peaks_world: np.ndarray,
                          nx: np.ndarray, ny: np.ndarray,
                          r0_world: float, rp0_world: float, lam_world: float,
                          smooth_age: float, asym_r: float) -> tuple[np.ndarray, np.ndarray]:
    """Exact continuous vector-segment & summit cross-profile S and rock hardness Rh in world coordinates."""
    lib = ensure_lib()
    H, W = shape
    segs_c = np.ascontiguousarray(segs_world.reshape(-1, 6) if len(segs_world) else np.zeros((0, 6)), dtype=np.float64)
    peaks_c = np.ascontiguousarray(peaks_world.reshape(-1, 3) if len(peaks_world) else np.zeros((0, 3)), dtype=np.float64)
    nx_c = np.ascontiguousarray(nx, dtype=np.float64)
    ny_c = np.ascontiguousarray(ny, dtype=np.float64)
    S_out = np.empty((H, W), dtype=np.float64)
    Rh_out = np.empty((H, W), dtype=np.float64)
    lib.vector_ridge_hardness(
        H, W, float(window[0]), float(window[1]), float(window[2]), float(window[3]),
        len(segs_c), segs_c, len(peaks_c), peaks_c,
        nx_c, ny_c,
        float(r0_world), float(rp0_world), float(lam_world),
        float(smooth_age), float(asym_r),
        S_out, Rh_out,
    )
    return S_out, Rh_out


def fractal2d(x: np.ndarray, y: np.ndarray, seed: int, wavelength: float = 1.0,
              octaves: int = 6, lacunarity: float = 2.0, hurst: float = 0.85,
              mode: str = "fbm", ridge_offset: float = 1.0, ridge_gain: float = 1.6,
              pixel_span: float = 0.0) -> np.ndarray:
    lib = ensure_lib()
    mode_id = {"fbm": 0, "billow": 1, "ridged": 2}[mode]
    xs = np.ascontiguousarray(x, dtype=np.float64).ravel()
    ys = np.ascontiguousarray(y, dtype=np.float64).ravel()
    out = np.empty_like(xs)
    lib.fractal_grid(
        xs.size, xs, ys, ctypes.c_uint64(seed & 0xFFFFFFFFFFFFFFFF),
        float(wavelength), int(octaves), float(lacunarity), float(hurst),
        float(ridge_offset), float(ridge_gain), mode_id, float(pixel_span), out,
    )
    return out.reshape(x.shape)


def worley2d(x: np.ndarray, y: np.ndarray, seed: int, spacing: float = 1.0) -> tuple[np.ndarray, np.ndarray]:
    lib = ensure_lib()
    xs = np.ascontiguousarray(x, dtype=np.float64).ravel()
    ys = np.ascontiguousarray(y, dtype=np.float64).ravel()
    f1 = np.empty_like(xs)
    f2 = np.empty_like(xs)
    lib.worley_grid(xs.size, xs, ys, ctypes.c_uint64(seed & 0xFFFFFFFFFFFFFFFF), float(spacing), f1, f2)
    return f1.reshape(x.shape), f2.reshape(x.shape)


def gabor2d(shape: tuple[int, int], bounds: tuple[float, float, float, float], seed: int,
            sigma: float, bearing: np.ndarray | float, wavelength: np.ndarray | float,
            amplitude: np.ndarray | float = 1.0, impulses_per_kernel: float = 6.0) -> np.ndarray:
    lib = ensure_lib()
    H, W = shape
    b_arr = np.ascontiguousarray(np.broadcast_to(bearing, (H, W)), dtype=np.float64)
    w_arr = np.ascontiguousarray(np.broadcast_to(wavelength, (H, W)), dtype=np.float64)
    a_arr = np.ascontiguousarray(np.broadcast_to(amplitude, (H, W)), dtype=np.float64)
    out = np.empty((H, W), dtype=np.float64)
    lib.gabor_grid(
        H, W, float(bounds[0]), float(bounds[1]), float(bounds[2]), float(bounds[3]),
        ctypes.c_uint64(seed & 0xFFFFFFFFFFFFFFFF), float(sigma), float(impulses_per_kernel),
        b_arr, w_arr, a_arr, out,
    )
    return out


def _buffer(a: np.ndarray) -> memoryview:
    return memoryview(np.ascontiguousarray(a, dtype=np.float64).reshape(-1))


def _points(x: np.ndarray, y: np.ndarray) -> memoryview:
    return _buffer(np.stack((x, y), axis=-1))


def conditioned(x: np.ndarray, y: np.ndarray, lengths: tuple[float, float],
                bearing: float, pin_xy: np.ndarray, pin_val: np.ndarray,
                pin_err: np.ndarray, seed: int, modes: int = 128) -> np.ndarray:
    """Evaluate paired coordinates in the same units as lengths and pins."""
    import atlas_native
    if pin_val.ndim != 1 or pin_err.shape != pin_val.shape or pin_xy.shape != (pin_val.size, 2):
        raise ValueError("Expected two coordinates, value and uncertainty per pin")
    pins = np.column_stack((pin_xy, pin_val, pin_err))
    data = atlas_native.conditioned(seed, lengths, bearing, modes, _points(x, y), _buffer(pins))
    return np.frombuffer(data, dtype=np.float64).reshape(x.shape)
