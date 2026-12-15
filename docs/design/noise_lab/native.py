"""Packed Python calls to Vellum & Vector numerical operations."""
from __future__ import annotations

import ctypes
import subprocess
from pathlib import Path

import atlas_native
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
    lib = ctypes.CDLL(str(so_path))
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
    _LIB = lib
    return lib


def branches(stick: np.ndarray, spawn: np.ndarray, root: int, particles: int, steps: int, seed: int):
    if stick.shape != spawn.shape or stick.ndim != 2 or stick.shape[0] != stick.shape[1]:
        raise ValueError("Expected square stick and spawn fields of equal shape")
    seg, junc = atlas_native.branches(seed, len(stick), _buffer(stick), _buffer(spawn), root, (particles,steps))
    return np.frombuffer(seg).reshape(-1,6), np.frombuffer(junc).reshape(-1,3)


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
    data = atlas_native.fractal(seed, _points(x,y), (wavelength, octaves, lacunarity, hurst),
                                mode, (ridge_offset,ridge_gain), pixel_span)
    return np.frombuffer(data).reshape(x.shape)


def worley2d(x: np.ndarray, y: np.ndarray, seed: int, spacing: float = 1.0) -> tuple[np.ndarray, np.ndarray]:
    data = atlas_native.cellular(seed, _points(x,y), spacing)
    values = np.frombuffer(data).reshape(*x.shape,2)
    return values[...,0], values[...,1]


def gabor2d(shape: tuple[int, int], bounds: tuple[float, float, float, float], seed: int,
            sigma: float, bearing: np.ndarray | float, wavelength: np.ndarray | float,
            amplitude: np.ndarray | float = 1.0, impulses_per_kernel: float = 6.0) -> np.ndarray:
    controls = np.stack([np.broadcast_to(v,shape) for v in (bearing,wavelength,amplitude)], axis=-1)
    data = atlas_native.gabor(seed, shape, bounds, sigma, impulses_per_kernel, _buffer(controls))
    return np.frombuffer(data).reshape(shape)


def heights(drafts: atlas_native.Drafts, candidate: str, xy: np.ndarray, fidelity_m: float = 0.0):
    """Sample an ordered transect on an existing computed candidate. All lengths in metres."""
    if xy.ndim != 2 or xy.shape[1] != 2:
        raise ValueError("Expected x,y pairs")
    return np.frombuffer(drafts.heights(candidate,_buffer(xy),fidelity_m))


def _buffer(a: np.ndarray) -> memoryview:
    return memoryview(np.ascontiguousarray(a, dtype=np.float64).reshape(-1))


def _points(x: np.ndarray, y: np.ndarray) -> memoryview:
    return _buffer(np.stack((x, y), axis=-1))


def conditioned(x: np.ndarray, y: np.ndarray, lengths: tuple[float, float],
                bearing: float, pin_xy: np.ndarray, pin_val: np.ndarray,
                pin_err: np.ndarray, seed: int, modes: int = 128) -> np.ndarray:
    """Evaluate paired coordinates in the same units as lengths and pins."""
    if pin_val.ndim != 1 or pin_err.shape != pin_val.shape or pin_xy.shape != (pin_val.size, 2):
        raise ValueError("Expected two coordinates, value and uncertainty per pin")
    pins = np.column_stack((pin_xy, pin_val, pin_err))
    data = atlas_native.conditioned(seed, lengths, bearing, modes, _points(x, y), _buffer(pins))
    return np.frombuffer(data, dtype=np.float64).reshape(x.shape)
