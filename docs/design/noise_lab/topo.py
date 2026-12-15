"""Topographic contour, shaded-relief, 3D perspective, and metric cross-section renderer
for published Vellum & Vector local-atlas GIS bundles (`.artifacts/local-atlas/maps/<map>/`).

Designed for fast (~5-18s, offline, zero server/DB required) visual evaluation of elevation
features across World -> Country -> Province -> City scales:
  - Unclipped hypsometric + bathymetric physical hillshading (no 1,200 m whiteout)
  - Minor + bold labeled index topographic contour lines in metres (`0 m` coast + bathymetry)
  - Summit elevation callout badges (`▲ <m> m`)
  - 3D oblique surface meshes + true metric E-W / S-N elevation cross-sections & swath envelopes
  - Repo-root-relative output paths under `.artifacts/local-atlas/topo/`
"""
from __future__ import annotations

import json
from pathlib import Path
import struct
import zlib

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.colors import LightSource, LinearSegmentedColormap
from matplotlib.patches import Rectangle
import numpy as np

from . import native

REPO_ROOT = native.REPO_ROOT
DEFAULT_MAPS_DIR = REPO_ROOT / ".artifacts" / "local-atlas" / "maps"
DEFAULT_TOPO_OUT = REPO_ROOT / ".artifacts" / "local-atlas" / "topo"

BG = "#101317"
LS = LightSource(azdeg=315, altdeg=36)

LAND_CMAP = LinearSegmentedColormap.from_list("vellum_land", [
    (0.00, "#355336"),
    (0.14, "#4f6b3e"),
    (0.30, "#7c7a4f"),
    (0.48, "#968162"),
    (0.66, "#8e847b"),
    (0.82, "#b4afa9"),
    (0.93, "#dedcd8"),
    (1.00, "#ffffff"),
])

OCEAN_CMAP = LinearSegmentedColormap.from_list("vellum_ocean", [
    (0.00, "#08182b"),
    (0.35, "#12365c"),
    (0.70, "#2b638e"),
    (0.92, "#5b96ba"),
    (1.00, "#8ec1da"),
])


def rel_path(path: Path) -> str:
    try:
        return str(path.resolve().relative_to(REPO_ROOT.resolve()))
    except ValueError:
        return str(path)


def load_tiff_bands(tif_path: Path) -> np.ndarray:
    """Return array of shape `(bands, rows, cols)` as float32 from a published GeoTIFF."""
    try:
        import tifffile
        arr = tifffile.imread(str(tif_path))
        if arr.ndim == 2:
            return arr[None, :, :].astype(np.float32)
        if arr.shape[0] <= 32 and arr.shape[1] > 32 and arr.shape[2] > 32:
            return arr.astype(np.float32)
        return np.moveaxis(arr, -1, 0).astype(np.float32)
    except Exception:
        pass
    try:
        import rasterio
        with rasterio.open(tif_path) as ds:
            return ds.read().astype(np.float32)
    except Exception:
        pass
    # Pure-Python fallback for uncompressed / Deflate float32 strip or tiled GeoTIFFs
    data = tif_path.read_bytes()
    endian = "<" if data[:2] == b"II" else ">"
    magic, ifd_off = struct.unpack_from(f"{endian}HI", data, 2)
    if magic != 42:
        raise ValueError(f"Unsupported TIFF magic {magic} in {tif_path}")
    num_entries = struct.unpack_from(f"{endian}H", data, ifd_off)[0]
    tags: dict[int, tuple[int, int, bytes]] = {}
    type_sizes = {1: 1, 2: 1, 3: 2, 4: 4, 5: 8, 11: 4, 12: 8}
    type_fmts = {1: "B", 3: "H", 4: "I", 11: "f", 12: "d"}
    for i in range(num_entries):
        tag, typ, cnt, val_raw = struct.unpack_from(f"{endian}HHII", data, ifd_off + 2 + i * 12)
        nbytes = cnt * type_sizes.get(typ, 1)
        if nbytes <= 4:
            raw = data[ifd_off + 2 + i * 12 + 8 : ifd_off + 2 + i * 12 + 8 + nbytes]
        else:
            raw = data[val_raw : val_raw + nbytes]
        tags[tag] = (typ, cnt, raw)

    def vals(tag_id: int, default=None):
        if tag_id not in tags:
            return default
        typ, cnt, raw = tags[tag_id]
        return struct.unpack(f"{endian}{cnt}{type_fmts[typ]}", raw)

    width = vals(256)[0]
    height = vals(257)[0]
    samples = vals(277, (1,))[0]
    comp = vals(259, (1,))[0]
    planar = vals(284, (1,))[0]
    predictor = vals(317, (1,))[0]

    def decode_chunk(buf: bytes, n_cols: int, n_samps: int) -> np.ndarray:
        raw = zlib.decompress(buf) if comp in (8, 32946) else buf
        if predictor == 2:
            b = np.frombuffer(raw, dtype=np.uint8).copy().reshape(-1, n_cols * 4 * n_samps)
            stride = n_samps * 4
            for col in range(stride, b.shape[1]):
                b[:, col] = (b[:, col].astype(np.uint16) + b[:, col - stride].astype(np.uint16)) & 0xFF
            raw = b.tobytes()
        elif predictor == 3:
            b = np.frombuffer(raw, dtype=np.uint8).copy().reshape(-1, n_cols * n_samps * 4)
            for col in range(n_samps, b.shape[1]):
                b[:, col] = (b[:, col].astype(np.uint16) + b[:, col - n_samps].astype(np.uint16)) & 0xFF
            out = np.empty_like(b)
            px = n_cols * n_samps
            for byte_i in range(4):
                src = (3 - byte_i) if endian == "<" else byte_i
                out[:, byte_i::4] = b[:, src * px : (src + 1) * px]
            raw = out.tobytes()
        return np.frombuffer(raw, dtype=f"{endian}f4")

    if 322 in tags:
        tw, th = vals(322)[0], vals(323)[0]
        offs, cnts = vals(324), vals(325)
        tx, ty = (width + tw - 1) // tw, (height + th - 1) // th
        if planar == 1:
            out = np.zeros((height, width, samples), dtype=np.float32)
            for idx, (o, bc) in enumerate(zip(offs, cnts)):
                arr = decode_chunk(data[o : o + bc], tw, samples).reshape(th, tw, samples)
                ry, rx = (idx // tx) * th, (idx % tx) * tw
                hh, ww = min(th, height - ry), min(tw, width - rx)
                out[ry : ry + hh, rx : rx + ww, :] = arr[:hh, :ww, :]
            return np.moveaxis(out, -1, 0)
        out = np.zeros((samples, height, width), dtype=np.float32)
        t_per_band = tx * ty
        for idx, (o, bc) in enumerate(zip(offs, cnts)):
            b_idx, rem = divmod(idx, t_per_band)
            arr = decode_chunk(data[o : o + bc], tw, 1).reshape(th, tw)
            ry, rx = (rem // tx) * th, (rem % tx) * tw
            hh, ww = min(th, height - ry), min(tw, width - rx)
            out[b_idx, ry : ry + hh, rx : rx + ww] = arr[:hh, :ww]
        return out

    rps = vals(278, (height,))[0]
    offs, cnts = vals(273), vals(279)
    strips_per_band = (height + rps - 1) // rps
    if planar == 1:
        out = np.zeros((height, width, samples), dtype=np.float32)
        for idx, (o, bc) in enumerate(zip(offs, cnts)):
            ry = idx * rps
            hh = min(rps, height - ry)
            out[ry : ry + hh, :, :] = decode_chunk(data[o : o + bc], width, samples).reshape(hh, width, samples)
        return np.moveaxis(out, -1, 0)
    out = np.zeros((samples, height, width), dtype=np.float32)
    for idx, (o, bc) in enumerate(zip(offs, cnts)):
        b_idx, rem = divmod(idx, strips_per_band)
        ry = rem * rps
        hh = min(rps, height - ry)
        out[b_idx, ry : ry + hh, :] = decode_chunk(data[o : o + bc], width, 1).reshape(hh, width)
    return out


def load_map_bundle(name: str, maps_dir: Path = DEFAULT_MAPS_DIR) -> dict:
    folder = maps_dir / name
    if not (folder / "map.json").exists():
        raise FileNotFoundError(f"Map bundle '{name}' not found at {rel_path(folder / 'map.json')}")
    meta = json.loads((folder / "map.json").read_text())
    bounds = meta["bounds"]  # [min_x, min_y, max_x, max_y] in metres
    tif_path = folder / "terrain.tif"
    if not tif_path.exists():
        raise FileNotFoundError(
            f"Missing {rel_path(tif_path)} — export it with `scripts/local-atlas.sh raster {name} terrain`"
        )
    bands = load_tiff_bands(tif_path)
    elev = bands[0]  # row 0 = north (max_y), row -1 = south (min_y)
    water = bands[2] if bands.shape[0] > 2 else np.zeros_like(elev)
    feats = []
    gj_path = folder / "features.geojson"
    if gj_path.exists():
        feats = json.loads(gj_path.read_text()).get("features", [])
    dx_m = (bounds[2] - bounds[0]) / max(elev.shape[1], 1)
    span_m = max(bounds[2] - bounds[0], bounds[3] - bounds[1])
    return {
        "name": name,
        "bounds": bounds,
        "elev": elev,
        "water": water,
        "features": feats,
        "dx_m": dx_m,
        "span_m": span_m,
    }


def shade_elevation(
    elev: np.ndarray,
    dx_m: float,
    hmax: float | None = None,
    bathy_min: float = -4500.0,
    vert_exag: float = 5.5,
) -> tuple[np.ndarray, float]:
    """Unclipped full-dynamic-range shaded bathymetry + alpine hypsometry."""
    land = elev >= 0.0
    if hmax is None:
        hmax = float(max(np.percentile(elev[land], 99.6), 900.0)) if np.any(land) else 1500.0
    ls_land = LS.shade(
        elev, cmap=LAND_CMAP, vert_exag=vert_exag, dx=dx_m, dy=dx_m,
        blend_mode="soft", vmin=0.0, vmax=hmax,
    )
    ls_ocean = LS.shade(
        elev, cmap=OCEAN_CMAP, vert_exag=vert_exag * 0.7, dx=dx_m, dy=dx_m,
        blend_mode="soft", vmin=bathy_min, vmax=0.0,
    )
    return np.where(land[..., None], ls_land, ls_ocean), hmax


def draw_topo_contours(
    ax,
    elev: np.ndarray,
    win: tuple[float, float, float, float],
    minor_m: float | None = None,
    major_m: float | None = None,
    label_major: bool = True,
    show_bathy: bool = True,
) -> tuple[float, float]:
    """Overlay minor + bold labeled index topographic contours (`0 m` shoreline + bathymetry)."""
    rows, cols = elev.shape
    xs = np.linspace(win[0] / 1000.0, win[2] / 1000.0, cols)
    ys = np.linspace(win[3] / 1000.0, win[1] / 1000.0, rows)
    xg, yg = np.meshgrid(xs, ys)

    land_vals = elev[elev >= 0.0]
    z_hi = float(elev.max())
    z_lo_land = float(np.percentile(land_vals, 2.0)) if land_vals.size else 0.0
    dz = max(z_hi - max(0.0, z_lo_land), 120.0)

    if minor_m is None or major_m is None:
        if dz <= 350.0:
            minor_m, major_m = 25.0, 100.0
        elif dz <= 750.0:
            minor_m, major_m = 50.0, 200.0
        elif dz <= 1450.0:
            minor_m, major_m = 100.0, 400.0
        elif dz <= 2600.0:
            minor_m, major_m = 150.0, 600.0
        else:
            minor_m, major_m = 200.0, 800.0

    if elev.min() < 0.0 < elev.max():
        ax.contour(xg, yg, elev, levels=[0.0], colors=["#0d2538"], linewidths=1.05, alpha=0.90, zorder=4)

    if show_bathy and elev.min() < -15.0:
        b_levels = [
            lv for lv in (-4000.0, -3000.0, -2000.0, -1000.0, -400.0, -150.0, -50.0, -15.0)
            if elev.min() < lv < min(elev.max(), -2.0)
        ]
        if b_levels:
            ax.contour(
                xg, yg, elev, levels=b_levels, colors=["#8ecae6"],
                linewidths=0.48, linestyles="--", alpha=0.52, zorder=3,
            )

    start_min = max(minor_m, np.ceil(max(0.0, float(elev.min())) / minor_m) * minor_m)
    all_min = np.arange(start_min, z_hi, minor_m)
    minor_levels = [float(lv) for lv in all_min if abs(round(lv / major_m) * major_m - lv) > 1e-3]
    if minor_levels:
        ax.contour(
            xg, yg, elev, levels=minor_levels,
            colors=["#231b12"], linewidths=0.48, alpha=0.52, zorder=4,
        )

    start_maj = max(major_m, np.ceil(max(0.0, float(elev.min())) / major_m) * major_m)
    major_levels = [float(lv) for lv in np.arange(start_maj, z_hi, major_m)]
    if major_levels:
        cs = ax.contour(
            xg, yg, elev, levels=major_levels,
            colors=["#140f0a"], linewidths=1.05, alpha=0.86, zorder=5,
        )
        if label_major and min(rows, cols) >= 48:
            ax.clabel(cs, inline=True, fontsize=7.0, fmt="%d m", colors="#110d08")

    return minor_m, major_m


def annotate_peak(ax, elev: np.ndarray, win: tuple[float, float, float, float]):
    """Mark the highest elevation pixel in `win` with its exact metre height (clamped away from edges/titles)."""
    iy, ix = np.unravel_index(int(np.argmax(elev)), elev.shape)
    rows, cols = elev.shape
    px = (win[0] + (ix / max(cols - 1, 1)) * (win[2] - win[0])) / 1000.0
    py = (win[3] - (iy / max(rows - 1, 1)) * (win[3] - win[1])) / 1000.0
    zmax = float(elev[iy, ix])
    ox = -38 if ix > 0.76 * cols else 5
    oy = -13 if iy < 0.20 * rows else 4
    ax.scatter([px], [py], s=26, c="#fff8e1", marker="^", edgecolors="#111", linewidths=0.8, zorder=8)
    ax.annotate(
        f"{zmax:.0f} m",
        xy=(px, py),
        xytext=(ox, oy),
        textcoords="offset points",
        fontsize=7.5,
        fontweight="bold",
        color="#111",
        bbox=dict(boxstyle="round,pad=0.16", fc="#fff8e1", ec="#333", alpha=0.86, lw=0.6),
        zorder=9,
    )


def _iter_lines(geom: dict):
    t = geom.get("type")
    c = geom.get("coordinates", [])
    if t == "LineString" and len(c) >= 2:
        yield np.asarray(c)[:, :2]
    elif t == "MultiLineString":
        for line in c:
            if len(line) >= 2:
                yield np.asarray(line)[:, :2]
    elif t == "Polygon":
        for ring in c[:1]:
            if len(ring) >= 3:
                yield np.asarray(ring)[:, :2]
    elif t == "MultiPolygon":
        for poly in c:
            for ring in poly[:1]:
                if len(ring) >= 3:
                    yield np.asarray(ring)[:, :2]


def _iter_points(geom: dict):
    t = geom.get("type")
    c = geom.get("coordinates", [])
    if t == "Point" and len(c) >= 2:
        yield (float(c[0]), float(c[1]))
    elif t == "MultiPoint":
        for pt in c:
            if len(pt) >= 2:
                yield (float(pt[0]), float(pt[1]))


def primary_ring_or_line(geom: dict) -> np.ndarray | None:
    t = geom.get("type")
    c = geom.get("coordinates", [])
    if t == "MultiPolygon" and c:
        best_area, best_ring = -1.0, None
        for poly in c:
            if not poly or len(poly[0]) < 3:
                continue
            arr = np.asarray(poly[0])[:, :2]
            area = 0.5 * abs(float(np.dot(arr[:, 0], np.roll(arr[:, 1], -1)) - np.dot(arr[:, 1], np.roll(arr[:, 0], -1))))
            if area > best_area:
                best_area, best_ring = area, arr
        return best_ring
    if t == "Polygon" and c and len(c[0]) >= 3:
        return np.asarray(c[0])[:, :2]
    if t == "MultiLineString" and c:
        best_len, best_line = -1.0, None
        for line in c:
            if len(line) < 2:
                continue
            arr = np.asarray(line)[:, :2]
            diffs = np.diff(arr, axis=0)
            ln = float(np.hypot(diffs[:, 0], diffs[:, 1]).sum())
            if ln > best_len:
                best_len, best_line = ln, arr
        return best_line
    if t == "LineString" and len(c) >= 2:
        return np.asarray(c)[:, :2]
    return None


def primary_bbox(geom: dict) -> tuple[float, float, float, float] | None:
    t = geom.get("type")
    if t == "MultiLineString":
        xs, ys = [], []
        for arr in _iter_lines(geom):
            xs.extend(arr[:, 0].tolist())
            ys.extend(arr[:, 1].tolist())
        return (min(xs), min(ys), max(xs), max(ys)) if xs else None
    arr = primary_ring_or_line(geom)
    if arr is not None and len(arr):
        return (float(arr[:, 0].min()), float(arr[:, 1].min()), float(arr[:, 0].max()), float(arr[:, 1].max()))
    xs, ys = [], []
    for px, py in _iter_points(geom):
        xs.append(px)
        ys.append(py)
    return (min(xs), min(ys), max(xs), max(ys)) if xs else None


def crop_window(bundle: dict, win: tuple[float, float, float, float]) -> tuple[np.ndarray, tuple[float, float, float, float]]:
    b = bundle["bounds"]
    elev = bundle["elev"]
    rows, cols = elev.shape
    x0, y0, x1, y1 = win
    w_req = min(x1 - x0, b[2] - b[0])
    h_req = min(y1 - y0, b[3] - b[1])
    if x0 < b[0]:
        x0, x1 = b[0], b[0] + w_req
    elif x1 > b[2]:
        x0, x1 = b[2] - w_req, b[2]
    if y0 < b[1]:
        y0, y1 = b[1], b[1] + h_req
    elif y1 > b[3]:
        y0, y1 = b[3] - h_req, b[3]
    c0 = int(np.clip(np.floor((x0 - b[0]) / (b[2] - b[0]) * cols), 0, cols - 2))
    c1 = int(np.clip(np.ceil((x1 - b[0]) / (b[2] - b[0]) * cols), c0 + 2, cols))
    r0 = int(np.clip(np.floor((b[3] - y1) / (b[3] - b[1]) * rows), 0, rows - 2))
    r1 = int(np.clip(np.ceil((b[3] - y0) / (b[3] - b[1]) * rows), r0 + 2, rows))
    ex0 = b[0] + (c0 / cols) * (b[2] - b[0])
    ex1 = b[0] + (c1 / cols) * (b[2] - b[0])
    ey1 = b[3] - (r0 / rows) * (b[3] - b[1])
    ey0 = b[3] - (r1 / rows) * (b[3] - b[1])
    return elev[r0:r1, c0:c1], (ex0, ey0, ex1, ey1)


def find_named(bnd: dict, name_substr: str) -> dict:
    for f in bnd["features"]:
        nm = (f.get("properties") or {}).get("name") or ""
        if name_substr.lower() in nm.lower():
            return f
    return {"properties": {"name": name_substr, "kind": "landform"}, "geometry": {}}


def custom_window(
    bnd: dict,
    name_substr: str,
    cx_km: float,
    cy_km: float,
    half_km: float,
    tx_km: float | None = None,
    ty_km: float | None = None,
) -> tuple[dict, dict, tuple[float, float, float, float], tuple[float, float], float]:
    f = find_named(bnd, name_substr)
    cx, cy, hs = cx_km * 1000.0, cy_km * 1000.0, half_km * 1000.0
    tx = (tx_km if tx_km is not None else cx_km) * 1000.0
    ty = (ty_km if ty_km is not None else cy_km) * 1000.0
    sub_e, exact = crop_window(bnd, (cx - hs, cy - hs, cx + hs, cy + hs))
    valid = sub_e[sub_e > -50.0]
    lo = float(np.percentile(valid, 5.0)) if valid.size else float(sub_e.min())
    relief = float(np.percentile(sub_e, 99.5) - lo)
    return (bnd, f, exact, (tx, ty), relief)


def _best_caldera_center(elev: np.ndarray, win: tuple[float, float, float, float]) -> tuple[float, float]:
    """Locate the most prominent ring-enclosed depression (`outer_ring_mean - floor`) inside `elev`."""
    from scipy import ndimage as ndi

    rows, cols = elev.shape
    if min(rows, cols) < 16:
        return (0.5 * (win[0] + win[2]), 0.5 * (win[1] + win[3]))
    # Subsample to ~90x90 for instant ring-minus-center scoring
    step = max(1, max(rows, cols) // 90)
    small = elev[::step, ::step].astype(np.float64)
    r_px = max(3, min(small.shape) // 9)
    y_idx, x_idx = np.ogrid[-r_px : r_px + 1, -r_px : r_px + 1]
    d = np.hypot(x_idx, y_idx)
    ring_kernel = ((d >= 0.72 * r_px) & (d <= 1.05 * r_px)).astype(np.float64)
    ring_kernel /= max(ring_kernel.sum(), 1.0)
    ring_mean = ndi.convolve(small, ring_kernel, mode="nearest")
    floor_smooth = ndi.gaussian_filter(small, sigma=max(1.0, 0.25 * r_px))
    elev_floor = max(250.0, float(np.percentile(small[small > 0.0], 45.0)) if np.any(small > 0.0) else 250.0)
    score = (ring_mean - floor_smooth) * (floor_smooth >= elev_floor)
    # Mask 12% outer border so window edges aren't picked
    my, mx = max(2, small.shape[0] // 8), max(2, small.shape[1] // 8)
    mask = np.zeros_like(score, dtype=bool)
    mask[my : small.shape[0] - my, mx : small.shape[1] - mx] = True
    score = np.where(mask, score, -1e9)
    iy, ix = np.unravel_index(int(np.argmax(score)), score.shape)
    orig_r = min(rows - 1, iy * step)
    orig_c = min(cols - 1, ix * step)
    px = win[0] + (orig_c / max(cols - 1, 1)) * (win[2] - win[0])
    py = win[3] - (orig_r / max(rows - 1, 1)) * (win[3] - win[1])
    return (float(px), float(py))


def pick_feature_windows(
    bundles: list[dict],
    kinds: tuple[str, ...],
    min_px: int = 84,
    count: int = 3,
) -> list[tuple[dict, dict, tuple[float, float, float, float], tuple[float, float], float]]:
    """Automatically select `count` spatially separated, readable landform windows across `bundles`:
    - Volcanoes center dead-on their actual summit peak (not clipped polygon bounds)
    - Calderas center dead-on their ring-enclosed collapse floor
    - Plateaus/mesas/escarpments require a genuine flat caprock bench + steep scarp drop and never zoom out past 155 km
    """
    candidates = []
    for bnd in bundles:
        mb = bnd["bounds"]
        dx = bnd["dx_m"]
        max_hs = min(0.46 * min(mb[2] - mb[0], mb[3] - mb[1]), 82.0 * dx if dx > 800.0 else 145.0 * dx)
        min_hs = 0.5 * min_px * dx
        for f in bnd["features"]:
            props = f.get("properties") or {}
            k = props.get("kind", "")
            if k not in kinds:
                continue
            geom = f.get("geometry") or {}
            bb = primary_bbox(geom)
            if bb is None:
                continue
            feat_span = max(bb[2] - bb[0], bb[3] - bb[1])
            if k in ("plateau", "mesa", "escarpment", "cuesta") and feat_span < 3.2 * dx:
                continue

            cx, cy = 0.5 * (bb[0] + bb[2]), 0.5 * (bb[1] + bb[3])
            hs = float(np.clip(0.58 * feat_span, min_hs, max(max_hs, min_hs)))

            if k in ("volcano", "shield-volcano"):
                # Search near polygon centroid (excluding clipped full-map polygons > 0.92 * map_span)
                if feat_span > 0.92 * max(mb[2] - mb[0], mb[3] - mb[1]):
                    continue
                probe = min(0.35 * feat_span, 55.0 * dx)
                p_bb = (cx - probe, cy - probe, cx + probe, cy + probe)
                search_e, swin = crop_window(bnd, p_bb)
                if search_e.size < 16:
                    continue
                iy, ix = np.unravel_index(int(np.argmax(search_e)), search_e.shape)
                cx = swin[0] + (ix / max(search_e.shape[1] - 1, 1)) * (swin[2] - swin[0])
                cy = swin[3] - (iy / max(search_e.shape[0] - 1, 1)) * (swin[3] - swin[1])
                hs = float(np.clip(48.0 * dx, min_hs, min(max_hs, 64.0 * dx)))
                tx, ty = cx, cy
            elif k == "caldera":
                if feat_span > 0.85 * max(mb[2] - mb[0], mb[3] - mb[1]):
                    continue
                search_e, swin = crop_window(bnd, bb)
                if search_e.size < 25:
                    continue
                cx, cy = _best_caldera_center(search_e, swin)
                hs = float(np.clip(52.0 * dx, min_hs, min(max_hs, 64.0 * dx)))
                tx, ty = cx, cy
            elif k == "crater":
                if feat_span > 0.85 * max(mb[2] - mb[0], mb[3] - mb[1]):
                    continue
                hs = float(np.clip(0.95 * feat_span, min_hs, max(max_hs, min_hs)))
                tx, ty = cx, cy
            else:
                tx, ty = cx, cy
                ring = primary_ring_or_line(geom)
                if ring is not None and feat_span > 2.0 * hs and len(ring) >= 8:
                    step = max(1, len(ring) // 36)
                    best_scarp = -1.0
                    probe = 22.0 * dx
                    for pt in ring[::step]:
                        px, py = float(pt[0]), float(pt[1])
                        if not (mb[0] + 0.25 * hs <= px <= mb[2] - 0.25 * hs and mb[1] + 0.25 * hs <= py <= mb[3] - 0.25 * hs):
                            continue
                        loc_e, _ = crop_window(bnd, (px - probe, py - probe, px + probe, py + probe))
                        if loc_e.size and np.mean(loc_e > 0.0) >= 0.65:
                            sc = float(np.percentile(loc_e, 96.0) - np.percentile(loc_e, 8.0))
                            if sc > best_scarp:
                                best_scarp = sc
                                cx, cy, tx, ty = px, py, px, py

            if not (mb[0] <= cx <= mb[2] and mb[1] <= cy <= mb[3]):
                continue
            sub_e, exact_win = crop_window(bnd, (cx - hs, cy - hs, cx + hs, cy + hs))
            min_land_frac = 0.22 if k == "crater" else 0.50
            if min(sub_e.shape) < min_px - 10 or float(np.mean(sub_e > 0.0)) < min_land_frac:
                continue
            valid = sub_e[sub_e > -50.0]
            relief = float(np.percentile(sub_e, 99.4) - (np.percentile(valid, 6.0) if valid.size else sub_e.min()))

            # For plateaus/mesas, reward windows that combine a flat upper tableland with a steep scarp drop
            table_bonus = 1.0
            if k in ("plateau", "mesa", "escarpment", "cuesta"):
                gy, gx = np.gradient(sub_e.astype(np.float64), dx)
                slope_deg = np.degrees(np.arctan(np.hypot(gx, gy)))
                z_med = float(np.percentile(sub_e, 55.0))
                upper_flat = float(np.mean((sub_e >= z_med) & (slope_deg < 3.5)))
                table_bonus = 0.35 + 2.2 * upper_flat

            named_bonus = 1.25 if not (props.get("name") or "").startswith(("Mountain ranges ", "Hills ")) else 0.85
            kind_bonus = 1.25 if k in ("range", "caldera", "plateau", "escarpment") else 1.0
            res_bonus = 1.38 if dx < 100.0 else (1.24 if dx < 400.0 else 1.0)
            score = relief * table_bonus * named_bonus * kind_bonus * res_bonus
            candidates.append((score, relief, bnd, f, exact_win, (tx, ty)))

    candidates.sort(key=lambda t: t[0], reverse=True)
    chosen = []
    seen_names: set[str] = set()
    for _, relief, bnd, f, win, fcenter in candidates:
        nm = ((f.get("properties") or {}).get("name") or "").strip().lower()
        if nm and nm in seen_names:
            continue
        cx, cy = 0.5 * (win[0] + win[2]), 0.5 * (win[1] + win[3])
        span = win[2] - win[0]
        if any(
            np.hypot(cx - 0.5 * (ow[0] + ow[2]), cy - 0.5 * (ow[1] + ow[3])) < 0.55 * max(span, ow[2] - ow[0])
            for _, _, ow, _, _ in chosen
        ):
            continue
        chosen.append((bnd, f, win, fcenter, relief))
        if nm:
            seen_names.add(nm)
        if len(chosen) >= count:
            break
    return chosen


def pick_coastal_island_windows(bundles: list[dict], count: int = 3):
    """Select the richest coastal-bay & offshore-island windows across bundles by shoreline
    perimeter density, balanced land/sea split (20%..80% land), and coastal/island relief.
    """
    candidates = []
    for bnd in bundles:
        mb = bnd["bounds"]
        dx = bnd["dx_m"]
        elev = bnd["elev"]
        rows, cols = elev.shape
        win_px = min(132, max(76, min(rows, cols) // 3))
        stride = max(24, win_px // 2)
        for r0 in range(4, max(5, rows - win_px - 3), stride):
            for c0 in range(4, max(5, cols - win_px - 3), stride):
                sub = elev[r0 : r0 + win_px, c0 : c0 + win_px]
                land = sub >= 0.0
                lf = float(np.mean(land))
                if not (0.18 <= lf <= 0.80):
                    continue
                # Shoreline perimeter transitions per pixel
                shore_edges = float(
                    np.mean(land[:, 1:] != land[:, :-1]) + np.mean(land[1:, :] != land[:-1])
                )
                if shore_edges < 0.018:
                    continue
                # Count distinct emergent island/headland components inside window
                from scipy import ndimage as ndi
                _, n_comp = ndi.label(land)
                relief = float(np.percentile(sub, 98.5) - np.percentile(sub, 5.0))
                x0 = mb[0] + (c0 / max(cols, 1)) * (mb[2] - mb[0])
                x1 = mb[0] + ((c0 + win_px) / max(cols, 1)) * (mb[2] - mb[0])
                y1 = mb[3] - (r0 / max(rows, 1)) * (mb[3] - mb[1])
                y0 = mb[3] - ((r0 + win_px) / max(rows, 1)) * (mb[3] - mb[1])
                cx, cy = 0.5 * (x0 + x1), 0.5 * (y0 + y1)
                res_w = 1.35 if dx < 450.0 else (1.15 if dx < 2_000.0 else 1.0)
                isle_w = 1.0 + 0.16 * min(n_comp, 8)
                score = shore_edges * (1.0 - abs(lf - 0.46)) * np.sqrt(max(relief, 80.0)) * res_w * isle_w
                tag = f"Coastal & Island Reach ({n_comp} land bodies)"
                fake_feat = {"properties": {"kind": "coast-island-system", "name": tag}}
                candidates.append((score, relief, bnd, fake_feat, (x0, y0, x1, y1), (cx, cy)))

    candidates.sort(key=lambda t: t[0], reverse=True)
    chosen = []
    for _, relief, bnd, feat, win, fcenter in candidates:
        cx, cy = fcenter
        span = win[2] - win[0]
        # Prefer variety across scales / disjoint locations
        if any(
            (ob["name"] == bnd["name"] and np.hypot(cx - oc[0], cy - oc[1]) < 0.85 * span)
            or np.hypot(cx - oc[0], cy - oc[1]) < 0.35 * max(span, ow[2] - ow[0])
            for ob, _, ow, oc, _ in chosen
        ):
            continue
        chosen.append((bnd, feat, win, fcenter, relief))
        if len(chosen) >= count:
            break
    return chosen


def render_overview(bundles: list[dict], out_path: Path) -> Path:
    """Render parent/world topography on top and up to 3 zoomed child maps with contours on bottom."""
    ordered = sorted(bundles, key=lambda b: b["span_m"], reverse=True)
    top = ordered[0]
    children = ordered[1:4]
    n_bot = max(len(children), 1)

    fig = plt.figure(figsize=(16.5, 13.5 if children else 8.5), facecolor=BG)
    if children:
        gs = fig.add_gridspec(2, n_bot, height_ratios=[1.35, 1.0], hspace=0.18, wspace=0.10,
                              left=0.035, right=0.985, top=0.93, bottom=0.04)
        ax_w = fig.add_subplot(gs[0, :])
    else:
        gs = fig.add_gridspec(1, 1, left=0.04, right=0.985, top=0.91, bottom=0.06)
        ax_w = fig.add_subplot(gs[0, 0])

    wb = top["bounds"]
    w_rgb, _ = shade_elevation(top["elev"], top["dx_m"], vert_exag=8.0)
    ax_w.imshow(w_rgb, extent=[wb[0] / 1000.0, wb[2] / 1000.0, wb[1] / 1000.0, wb[3] / 1000.0], origin="upper")
    w_min, w_maj = draw_topo_contours(
        ax_w, top["elev"], tuple(wb),
        minor_m=400.0 if top["span_m"] > 2_000_000 else None,
        major_m=1200.0 if top["span_m"] > 2_000_000 else None,
        label_major=top["span_m"] <= 2_000_000,
        show_bathy=True,
    )
    palette = ["#ffca28", "#ff7043", "#00e5ff"]
    for idx, child in enumerate(children):
        cb = child["bounds"]
        ax_w.add_patch(Rectangle(
            (cb[0] / 1000.0, cb[1] / 1000.0), (cb[2] - cb[0]) / 1000.0, (cb[3] - cb[1]) / 1000.0,
            fill=False, edgecolor=palette[idx % len(palette)], lw=1.6, zorder=9,
        ))
    w_km = (wb[2] - wb[0]) / 1000.0
    h_km = (wb[3] - wb[1]) / 1000.0
    ax_w.set_title(
        f"Published Topography ({top['name']} · {w_km:,.0f} × {h_km:,.0f} km · contours {w_min:.0f}/{w_maj:.0f} m · max {top['elev'].max():.0f} m, min {top['elev'].min():.0f} m)",
        color="#f0f2f5", fontsize=12.2, loc="left", pad=6,
    )
    ax_w.tick_params(colors="#88929b", labelsize=8)
    for sp in ax_w.spines.values():
        sp.set_color("#303841")

    if children:
        land_peaks = [
            float(np.percentile(c["elev"][c["elev"] >= 0], 99.6))
            for c in children if np.any(c["elev"] >= 0)
        ]
        shared_hmax = max(land_peaks + [1200.0])
        for idx, bnd in enumerate(children):
            ax = fig.add_subplot(gs[1, idx])
            bb = bnd["bounds"]
            vex = 3.5 if bnd["dx_m"] < 100.0 else (5.0 if bnd["dx_m"] < 400.0 else 6.5)
            rgb, _ = shade_elevation(bnd["elev"], bnd["dx_m"], hmax=shared_hmax, vert_exag=vex)
            ax.imshow(rgb, extent=[bb[0] / 1000.0, bb[2] / 1000.0, bb[1] / 1000.0, bb[3] / 1000.0], origin="upper")
            c_min, c_maj = draw_topo_contours(ax, bnd["elev"], tuple(bb), label_major=True, show_bathy=True)
            annotate_peak(ax, bnd["elev"], tuple(bb))
            for sub_i in range(idx + 1, len(children)):
                sb = children[sub_i]["bounds"]
                if sb[0] >= bb[0] and sb[2] <= bb[2] and sb[1] >= bb[1] and sb[3] <= bb[3]:
                    ax.add_patch(Rectangle(
                        (sb[0] / 1000.0, sb[1] / 1000.0), (sb[2] - sb[0]) / 1000.0, (sb[3] - sb[1]) / 1000.0,
                        fill=False, edgecolor=palette[sub_i % len(palette)], lw=1.5, zorder=9,
                    ))
            sx_km, sy_km = (bb[2] - bb[0]) / 1000.0, (bb[3] - bb[1]) / 1000.0
            ax.set_title(
                f"{idx + 1}. {bnd['name']} ({sx_km:.0f} × {sy_km:.0f} km)\ndx={bnd['dx_m']:.0f} m · contours {c_min:.0f}/{c_maj:.0f} m · peak {bnd['elev'].max():.0f} m",
                color="#eaeef2", fontsize=10.0, loc="left",
            )
            ax.tick_params(colors="#88929b", labelsize=7.5)
            for sp in ax.spines.values():
                sp.set_color(palette[idx % len(palette)])
                sp.set_linewidth(1.3)

    fig.suptitle(
        "Vellum & Vector Published Topography — Elevation, Hillshade & Topographic Contour Lines",
        color="#ffffff", fontsize=14.2, fontweight="bold", x=0.035, ha="left", y=0.975,
    )
    out_path.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(out_path, dpi=130, facecolor=BG)
    plt.close(fig)
    return out_path


def render_family_sheet(
    picks: list[tuple[dict, dict, tuple[float, float, float, float], tuple[float, float], float]],
    family_title: str,
    out_path: Path,
) -> Path:
    """Render 3-row topography evaluation sheet:
    Row 1: Unclipped hypsometric hillshade + minor & labeled index contours + peak badge + transect axes
    Row 2: 3D oblique surface mesh
    Row 3: Metric E-W and S-N elevation cross-sections + swath min..max envelope
    """
    n_cols = len(picks)
    fig = plt.figure(figsize=(5.4 * n_cols, 13.8), facecolor=BG)

    for col_i, (bnd, f, req_win, fcenter, _relief) in enumerate(picks):
        sub_e, win = crop_window(bnd, req_win)
        props = f.get("properties") or {}
        kind = props.get("kind", "landform")
        fname = props.get("name") or kind.replace("-", " ").title()
        style_tag = props.get("structuralStyle") or ""
        kind_lbl = f"{kind} · {style_tag}" if style_tag else kind
        span_x_km = (win[2] - win[0]) / 1000.0
        span_y_km = (win[3] - win[1]) / 1000.0
        local_hmax = float(max(np.percentile(sub_e, 99.6), 450.0))

        fx = float(np.clip(fcenter[0], win[0] + 0.08 * (win[2] - win[0]), win[2] - 0.08 * (win[2] - win[0])))
        fy = float(np.clip(fcenter[1], win[1] + 0.08 * (win[3] - win[1]), win[3] - 0.08 * (win[3] - win[1])))
        rmid = int(np.clip(round((win[3] - fy) / max(win[3] - win[1], 1.0) * (sub_e.shape[0] - 1)), 1, sub_e.shape[0] - 2))
        cmid = int(np.clip(round((fx - win[0]) / max(win[2] - win[0], 1.0) * (sub_e.shape[1] - 1)), 1, sub_e.shape[1] - 2))

        # Row 1: Plan topography + minor & labeled index contours + peak callout
        ax_plan = fig.add_subplot(3, n_cols, col_i + 1)
        vex = 4.0 if bnd["dx_m"] < 100.0 else (5.5 if bnd["dx_m"] < 400.0 else 7.0)
        rgb, _ = shade_elevation(sub_e, bnd["dx_m"], hmax=local_hmax, vert_exag=vex)
        ax_plan.imshow(rgb, extent=[win[0] / 1000.0, win[2] / 1000.0, win[1] / 1000.0, win[3] / 1000.0], origin="upper")
        c_min, c_maj = draw_topo_contours(ax_plan, sub_e, win, label_major=True, show_bathy=True)
        annotate_peak(ax_plan, sub_e, win)
        ax_plan.set_xlim(win[0] / 1000.0, win[2] / 1000.0)
        ax_plan.set_ylim(win[1] / 1000.0, win[3] / 1000.0)
        ax_plan.axhline(fy / 1000.0, color="#f0a050", lw=1.0, ls=":", alpha=0.88, zorder=7)
        ax_plan.axvline(fx / 1000.0, color="#7fd4ff", lw=1.0, ls=":", alpha=0.82, zorder=7)
        ax_plan.set_title(
            f"{fname} [{kind_lbl}]\n{bnd['name']} · {span_x_km:.0f}×{span_y_km:.0f} km (dx={bnd['dx_m']:.0f} m) · contours {c_min:.0f}/{c_maj:.0f} m",
            color="#f0f2f5", fontsize=9.4, loc="left",
        )
        ax_plan.tick_params(colors="#7c8792", labelsize=7.5)
        for sp in ax_plan.spines.values():
            sp.set_color("#303841")

        # Row 2: 3D oblique surface mesh
        ax_3d = fig.add_subplot(3, n_cols, n_cols + col_i + 1, projection="3d")
        step = max(1, max(sub_e.shape) // 125)
        h_sub = np.maximum(sub_e[::step, ::step], -320.0 if kind == "coast-island-system" else -60.0)
        rgb_sub = rgb[::step, ::step]
        nr, nc = h_sub.shape
        xg, yg = np.meshgrid(np.linspace(0, span_x_km, nc), np.linspace(span_y_km, 0, nr))
        ax_3d.set_facecolor(BG)
        ax_3d.plot_surface(
            xg, yg, h_sub, facecolors=rgb_sub,
            rstride=1, cstride=1, linewidth=0, antialiased=True, shade=False,
        )
        z_lo = float(min(0.0, h_sub.min()))
        z_hi = float(max(h_sub.max() * 1.08, z_lo + 400.0))
        ax_3d.set_zlim(z_lo, z_hi)
        ax_3d.view_init(elev=30, azim=-136)
        ax_3d.set_box_aspect((1.0, max(nr / max(nc, 1), 0.65), 0.24), zoom=1.34)
        ax_3d.set_axis_off()
        ax_3d.set_title(f"3D Perspective · peak {sub_e.max():.0f} m", color="#cfd8dc", fontsize=9.8, loc="left", y=0.90)

        # Row 3: Metric cross-sections
        ax_sec = fig.add_subplot(3, n_cols, 2 * n_cols + col_i + 1)
        ax_sec.set_facecolor("#161a20")
        x_km = np.linspace((win[0] - fx) / 1000.0, (win[2] - fx) / 1000.0, sub_e.shape[1])
        y_km = np.linspace((win[1] - fy) / 1000.0, (win[3] - fy) / 1000.0, sub_e.shape[0])
        r_lo, r_hi = max(0, rmid - sub_e.shape[0] // 8), min(sub_e.shape[0], rmid + sub_e.shape[0] // 8 + 1)
        ax_sec.fill_between(x_km, sub_e[r_lo:r_hi, :].min(axis=0), sub_e[r_lo:r_hi, :].max(axis=0),
                            color="#f0a050", alpha=0.16, label="Swath min..max")
        ax_sec.plot(x_km, sub_e[rmid, :], color="#f0a050", lw=1.8, label="E–W transect")
        ax_sec.plot(y_km, sub_e[::-1, cmid], color="#7fd4ff", lw=1.4, alpha=0.9, label="S–N transect")
        ax_sec.axhline(0.0, color="#455a64", lw=0.8, ls="--")
        ax_sec.axvline(0.0, color="#546e7a", lw=0.7, ls=":")
        lim_km = max(abs(x_km[0]), abs(x_km[-1]), abs(y_km[0]), abs(y_km[-1]))
        ax_sec.set_xlim(-lim_km, lim_km)
        ax_sec.set_ylim(min(-40.0, float(sub_e.min()) - 30.0), float(sub_e.max()) * 1.10 + 50.0)
        ax_sec.set_xlabel("Offset from transect center (km)", color="#90a4ae", fontsize=8.5)
        if col_i == 0:
            ax_sec.set_ylabel("Elevation (m)", color="#90a4ae", fontsize=9)
            ax_sec.legend(loc="upper right", fontsize=7.5, facecolor="#1c222b", edgecolor="#303841", labelcolor="#cfd8dc")
        ax_sec.tick_params(colors="#7c8792", labelsize=8)
        for sp in ax_sec.spines.values():
            sp.set_color("#303841")
        ax_sec.set_title("Metric Cross-Sections (m a.s.l.)", color="#cfd8dc", fontsize=9.8, loc="left")

    fig.subplots_adjust(left=0.05, right=0.985, bottom=0.05, top=0.91, wspace=0.15, hspace=0.22)
    fig.suptitle(family_title, color="#ffffff", fontsize=14, fontweight="bold", x=0.05, ha="left", y=0.972)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(out_path, dpi=130, facecolor=BG)
    plt.close(fig)
    return out_path


def discover_default_maps(maps_dir: Path = DEFAULT_MAPS_DIR) -> list[str]:
    preferred = ["geo-world", "geo-country", "geo-province", "geo-city"]
    found = [m for m in preferred if (maps_dir / m / "terrain.tif").exists()]
    if found:
        return found
    all_maps = []
    if maps_dir.exists():
        for d in sorted(maps_dir.iterdir()):
            if (d / "map.json").exists() and (d / "terrain.tif").exists():
                meta = json.loads((d / "map.json").read_text())
                b = meta["bounds"]
                span = max(b[2] - b[0], b[3] - b[1])
                all_maps.append((span, d.name))
    all_maps.sort(reverse=True)
    return [name for _, name in all_maps[:4]]


def parse_window_spec(spec: str, by_name: dict[str, dict]):
    """Parse `MAP:NAME:CX_KM,CY_KM,HALF_KM[:TX_KM,TY_KM]` into a `custom_window` tuple."""
    parts = spec.split(":")
    if len(parts) not in (3, 4):
        raise ValueError(f"Expected MAP:NAME:CX_KM,CY_KM,HALF_KM[:TX_KM,TY_KM], got '{spec}'")
    mname, label, coords = parts[0], parts[1], parts[2]
    cx, cy, hs = [float(v) for v in coords.split(",")]
    tx, ty = ([float(v) for v in parts[3].split(",")] if len(parts) == 4 else (cx, cy))
    return custom_window(by_name[mname], label, cx, cy, hs, tx_km=tx, ty_km=ty)


def render_topo_suite(
    map_names: list[str] | None = None,
    out_dir: Path = DEFAULT_TOPO_OUT,
    maps_dir: Path = DEFAULT_MAPS_DIR,
    windows: list[str] | None = None,
) -> list[Path]:
    names = map_names or discover_default_maps(maps_dir)
    if not names:
        raise FileNotFoundError(f"No exported map bundles with terrain.tif found under {rel_path(maps_dir)}")
    bundles = [load_map_bundle(n, maps_dir=maps_dir) for n in names]
    by_name = {b["name"]: b for b in bundles}
    written: list[Path] = []

    if windows:
        picks = [parse_window_spec(w, by_name) for w in windows]
        written.append(render_family_sheet(
            picks,
            "Published Topography — Custom Feature Windows (Contours, 3D Surface & Cross-Sections)",
            out_dir / "custom_windows_topo.png",
        ))
        return written

    written.append(render_overview(bundles, out_dir / "product_world_and_multiscale_overview.png"))

    fine_bundles = [b for b in sorted(bundles, key=lambda b: b["dx_m"]) if b["span_m"] < 2_500_000] or bundles

    mtn_picks = pick_feature_windows(fine_bundles, ("range", "fold-belt", "fault-blocks", "hill"), min_px=80, count=3)
    if mtn_picks:
        written.append(render_family_sheet(
            mtn_picks,
            "Main Product — Mountains (Orogens): Topographic Contours, 3D Relief & Metric Cross-Sections",
            out_dir / "product_mountains_plan_3d_sections.png",
        ))

    plat_picks = pick_feature_windows(fine_bundles, ("plateau", "escarpment", "cuesta", "mesa"), min_px=72, count=3)
    if plat_picks:
        written.append(render_family_sheet(
            plat_picks,
            "Main Product — Plateaus, Escarpments & Mesas: Topographic Contours, 3D Relief & Metric Cross-Sections",
            out_dir / "product_plateaus_escarpments_plan_3d_sections.png",
        ))

    cal_picks = pick_feature_windows(fine_bundles, ("caldera",), min_px=42, count=2)
    cone_picks = pick_feature_windows(fine_bundles, ("volcano", "shield-volcano"), min_px=42, count=2)
    volc_picks = (cal_picks[:2] + cone_picks[:1]) if cone_picks else cal_picks[:3]
    if len(volc_picks) < 3:
        for cp in cone_picks + cal_picks:
            if len(volc_picks) >= 3:
                break
            if cp not in volc_picks:
                volc_picks.append(cp)
    if volc_picks:
        written.append(render_family_sheet(
            volc_picks,
            "Main Product — Volcanoes & Calderas: Topographic Contours, 3D Relief & Metric Cross-Sections",
            out_dir / "product_volcanics_calderas_plan_3d_sections.png",
        ))

    coast_picks = pick_coastal_island_windows(bundles, count=3)
    if coast_picks:
        written.append(render_family_sheet(
            coast_picks,
            "Main Product — Coasts, Bays & Islands: Topographic/Bathymetric Contours, 3D Relief & Cross-Sections",
            out_dir / "product_coasts_islands_plan_3d_sections.png",
        ))

    crater_picks = pick_feature_windows(bundles, ("crater",), min_px=34, count=3)
    if crater_picks:
        written.append(render_family_sheet(
            crater_picks,
            "Main Product — Impact Craters & Astroblemes: Topographic Contours, 3D Relief & Cross-Sections",
            out_dir / "product_craters_impacts_plan_3d_sections.png",
        ))

    return written
