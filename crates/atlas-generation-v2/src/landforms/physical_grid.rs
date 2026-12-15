//! Packed numerical grid solvers for physically motivated 3D landform synthesis:
//! exact 2D separable Euclidean distance transforms, directional bucketed cross-profiles,
//! Barnes (2014) priority-flood depression filling, Freeman/Quinn Multi-Flow-Direction (`MFD`)
//! drainage accumulation, hardness-modulated stream-power channel incision, hillslope diffusion,
//! and angle-of-repose talus apron relaxation, backed by [`atlas_hpc`].
use crate::spatial::Point;
use atlas_hpc::{BitSet, Direction, KeyedHeap, NumericKey, RadixScratch};
use atlas_map::Bounds;

const DX: [isize; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
const DY: [isize; 8] = [0, 1, 1, 1, 0, -1, -1, -1];
const DIST8: [f64; 8] = [
    1.0,
    std::f64::consts::SQRT_2,
    1.0,
    std::f64::consts::SQRT_2,
    1.0,
    std::f64::consts::SQRT_2,
    1.0,
    std::f64::consts::SQRT_2,
];
const CONTOUR8: [f64; 8] = [
    0.5,
    std::f64::consts::FRAC_1_SQRT_2 * 0.5,
    0.5,
    std::f64::consts::FRAC_1_SQRT_2 * 0.5,
    0.5,
    std::f64::consts::FRAC_1_SQRT_2 * 0.5,
    0.5,
    std::f64::consts::FRAC_1_SQRT_2 * 0.5,
];

/// Reusable packed work buffers for landform grid synthesis (stays out of persisted products).
pub struct GridScratch {
    heap: KeyedHeap,
    radix: RadixScratch,
    seen: BitSet,
    filled: Vec<f64>,
    recv: Vec<i32>,
    order: Vec<usize>,
    pub area: Vec<f64>,
    pub slope: Vec<f64>,
    sp_buf: Vec<f64>,
    erosion: Vec<f64>,
    blur_a: Vec<f64>,
    blur_b: Vec<f64>,
    talus_delta: Vec<f64>,
    // Separable 2D exact EDT buffers
    edt_col_d2: Vec<f64>,
    edt_col_y: Vec<u32>,
    edt_v: Vec<usize>,
    edt_z: Vec<f64>,
    edt_mask: Vec<bool>,
    pub(crate) edt_dist: Vec<f64>,
    pub(crate) edt_src: Vec<u32>,
}

impl Default for GridScratch {
    fn default() -> Self {
        Self {
            heap: KeyedHeap::new([Direction::Ascending], Direction::Ascending),
            radix: RadixScratch::default(),
            seen: BitSet::new(0),
            filled: Vec::new(),
            recv: Vec::new(),
            order: Vec::new(),
            area: Vec::new(),
            slope: Vec::new(),
            sp_buf: Vec::new(),
            erosion: Vec::new(),
            blur_a: Vec::new(),
            blur_b: Vec::new(),
            talus_delta: Vec::new(),
            edt_col_d2: Vec::new(),
            edt_col_y: Vec::new(),
            edt_v: Vec::new(),
            edt_z: Vec::new(),
            edt_mask: Vec::new(),
            edt_dist: Vec::new(),
            edt_src: Vec::new(),
        }
    }
}

#[inline]
pub(crate) fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0).max(1e-12)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Normalize `values` into `[0, 1]` between approximate `[lo_pct, hi_pct]` quantiles (`0..=100`).
pub(crate) fn norm01_into(
    values: &[f64],
    lo_pct: f64,
    hi_pct: f64,
    scratch: &mut Vec<f64>,
    out: &mut [f64],
) {
    assert_eq!(values.len(), out.len());
    if values.is_empty() {
        return;
    }
    let (a0, a1) = if lo_pct <= 0.0 && hi_pct >= 100.0 {
        let mut mn = f64::INFINITY;
        let mut mx = f64::NEG_INFINITY;
        for &v in values {
            if v < mn {
                mn = v;
            }
            if v > mx {
                mx = v;
            }
        }
        (mn, mx)
    } else {
        // Subsample at most ~4096 values for fast quantile bounds.
        let stride = (values.len() / 4096).max(1);
        scratch.clear();
        scratch.extend(values.iter().step_by(stride).copied());
        // hpc-exempt: small (~4096 element) subsampled quantile scratch.
        scratch.sort_unstable_by(f64::total_cmp);
        let n = scratch.len();
        let i0 = (((lo_pct / 100.0) * (n - 1) as f64).round() as usize).min(n - 1);
        let i1 = (((hi_pct / 100.0) * (n - 1) as f64).round() as usize).min(n - 1);
        (scratch[i0], scratch[i1])
    };
    let inv = 1.0 / (a1 - a0 + 1e-12);
    for (dst, &v) in out.iter_mut().zip(values) {
        *dst = ((v - a0) * inv).clamp(0.0, 1.0);
    }
}

/// Normalize `values` into `[0, 1]` between `[lo_pct, hi_pct]` quantiles computed strictly over
/// cells where `active[i]` is `true` (setting inactive cells in `out` to `0.0`).
pub(crate) fn norm01_active(
    values: &[f64],
    active: &[bool],
    lo_pct: f64,
    hi_pct: f64,
    scratch: &mut Vec<f64>,
    out: &mut [f64],
) {
    assert_eq!(values.len(), out.len());
    assert_eq!(values.len(), active.len());
    scratch.clear();
    let stride = (values.len() / 6144).max(1);
    for i in (0..values.len()).step_by(stride) {
        if active[i] {
            scratch.push(values[i]);
        }
    }
    if scratch.len() < 16 {
        scratch.clear();
        for (i, &v) in values.iter().enumerate() {
            if active[i] {
                scratch.push(v);
            }
        }
    }
    if scratch.is_empty() {
        out.fill(0.0);
        return;
    }
    // hpc-exempt: small (~4096 element) subsampled quantile scratch over active landform mask.
    scratch.sort_unstable_by(f64::total_cmp);
    let n = scratch.len();
    let i0 = (((lo_pct / 100.0) * (n - 1) as f64).round() as usize).min(n - 1);
    let i1 = (((hi_pct / 100.0) * (n - 1) as f64).round() as usize).min(n - 1);
    let a0 = scratch[i0];
    let a1 = scratch[i1];
    let inv = 1.0 / (a1 - a0 + 1e-12);
    for i in 0..values.len() {
        out[i] = if active[i] {
            ((values[i] - a0) * inv).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
}

/// Exact continuous vector-segment (`[ax, ay, bx, by, wa, wb]`) and discrete-summit (`[qx, qy, ph]`)
/// cross-profile `s_out` and structural rock-hardness `rh_out` evaluator in world coordinates,
/// with zero EDT bucket quantization.
#[expect(
    clippy::too_many_arguments,
    reason = "Continuous vector ridge & summit kernel evaluates segments, peaks, normal grids, radii, age, and asymmetry directly into S and Rh buffers"
)]
pub fn vector_ridge_hardness(
    bounds: Bounds,
    rows: usize,
    cols: usize,
    segs_world: &[(Point, Point, f64, f64)],
    peaks_world: &[[f64; 3]],
    nx_grid: &[f64],
    ny_grid: &[f64],
    (r0_world, rp0_world, lam_world): (f64, f64, f64),
    (smooth_age, asym_r): (f64, f64),
    s_out: &mut [f64],
    rh_out: &mut [f64],
) {
    s_out.fill(0.0);
    rh_out.fill(0.0);
    if rows < 2 || cols < 2 {
        return;
    }
    let dx_px = (bounds.2 - bounds.0) / (cols - 1) as f64;
    let dy_px = (bounds.3 - bounds.1) / (rows - 1) as f64;
    let max_mult = 1.0 + asym_r.abs();

    let prof_eval = |t: f64, p_sharp: f64| -> f64 {
        if t >= 1.0 {
            0.0
        } else if t <= 0.0 {
            1.0
        } else {
            let sharp_v = (1.0 - t).powf(p_sharp);
            let u = 1.0 - t * t;
            (1.0 - smooth_age) * sharp_v + smooth_age * (u * u)
        }
    };

    for &(a, b, wa, wb) in segs_world {
        let wmax = wa.max(wb);
        if wmax <= 1e-6 {
            continue;
        }
        let wmax_sqrt = wmax.sqrt();
        let reach =
            (r0_world * (0.3 + 0.7 * wmax) * max_mult).max(lam_world * (0.4 + 0.6 * wmax) * 4.2);
        let reach2 = reach * reach;
        let min_x = a[0].min(b[0]) - reach;
        let max_x = a[0].max(b[0]) + reach;
        let min_y = a[1].min(b[1]) - reach;
        let max_y = a[1].max(b[1]) + reach;
        if max_x < bounds.0 || min_x > bounds.2 || max_y < bounds.1 || min_y > bounds.3 {
            continue;
        }
        let c0 = (((min_x - bounds.0) / dx_px).floor() as isize).max(0) as usize;
        let c1 =
            (((max_x - bounds.0) / dx_px).ceil() as isize).clamp(0, cols as isize - 1) as usize;
        let r0 = (((min_y - bounds.1) / dy_px).floor() as isize).max(0) as usize;
        let r1 =
            (((max_y - bounds.1) / dy_px).ceil() as isize).clamp(0, rows as isize - 1) as usize;

        let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = vx * vx + vy * vy;
        for r in r0..=r1 {
            let py = bounds.1 + r as f64 * dy_px;
            let row_off = r * cols;
            for c in c0..=c1 {
                let idx = row_off + c;
                if wmax <= s_out[idx] && wmax_sqrt <= rh_out[idx] {
                    continue;
                }
                let px = bounds.0 + c as f64 * dx_px;
                let t = if l2 > 1e-18 {
                    (((px - a[0]) * vx + (py - a[1]) * vy) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (qx, qy) = (a[0] + t * vx, a[1] + t * vy);
                let (rx, ry) = (px - qx, py - qy);
                let d2 = rx * rx + ry * ry;
                if d2 > reach2 {
                    continue;
                }
                let w = (wa + t * (wb - wa)).max(0.0);
                let w_sqrt = w.sqrt();
                if w <= s_out[idx] && w_sqrt <= rh_out[idx] {
                    continue;
                }
                let d = d2.sqrt();
                if w > s_out[idx] {
                    let cos_a = if d > 1e-12 {
                        (rx * nx_grid[idx] + ry * ny_grid[idx]) / d
                    } else {
                        0.0
                    };
                    let rad = r0_world * (0.3 + 0.7 * w) * (1.0 + asym_r * cos_a);
                    if rad > 1e-12 && d < rad {
                        let sv = w * prof_eval(d / rad, 1.8);
                        if sv > s_out[idx] {
                            s_out[idx] = sv;
                        }
                    }
                }
                if w_sqrt > rh_out[idx] {
                    let hl = lam_world * (0.4 + 0.6 * w);
                    if hl > 1e-12 {
                        let hv = w_sqrt * (-d / hl).exp();
                        if hv > rh_out[idx] {
                            rh_out[idx] = hv;
                        }
                    }
                }
            }
        }
    }

    for &[qx, qy, ph] in peaks_world {
        if ph <= 1e-6 {
            continue;
        }
        let ph_sqrt = ph.sqrt();
        let reach =
            (rp0_world * (0.3 + 0.7 * ph) * max_mult).max(lam_world * (0.4 + 0.6 * ph) * 4.2);
        let reach2 = reach * reach;
        if qx + reach < bounds.0
            || qx - reach > bounds.2
            || qy + reach < bounds.1
            || qy - reach > bounds.3
        {
            continue;
        }
        let c0 = (((qx - reach - bounds.0) / dx_px).floor() as isize).max(0) as usize;
        let c1 = (((qx + reach - bounds.0) / dx_px).ceil() as isize).clamp(0, cols as isize - 1)
            as usize;
        let r0 = (((qy - reach - bounds.1) / dy_px).floor() as isize).max(0) as usize;
        let r1 = (((qy + reach - bounds.1) / dy_px).ceil() as isize).clamp(0, rows as isize - 1)
            as usize;

        for r in r0..=r1 {
            let py = bounds.1 + r as f64 * dy_px;
            let row_off = r * cols;
            for c in c0..=c1 {
                let idx = row_off + c;
                if ph <= s_out[idx] && ph_sqrt <= rh_out[idx] {
                    continue;
                }
                let px = bounds.0 + c as f64 * dx_px;
                let (rx, ry) = (px - qx, py - qy);
                let d2 = rx * rx + ry * ry;
                if d2 > reach2 {
                    continue;
                }
                let d = d2.sqrt();
                if ph > s_out[idx] {
                    let cos_a = if d > 1e-12 {
                        (rx * nx_grid[idx] + ry * ny_grid[idx]) / d
                    } else {
                        0.0
                    };
                    let rad = rp0_world * (0.3 + 0.7 * ph) * (1.0 + asym_r * cos_a);
                    if rad > 1e-12 && d < rad {
                        let sv = ph * prof_eval(d / rad, 1.5);
                        if sv > s_out[idx] {
                            s_out[idx] = sv;
                        }
                    }
                }
                if ph_sqrt > rh_out[idx] {
                    let hl = lam_world * (0.4 + 0.6 * ph);
                    if hl > 1e-12 {
                        let hv = ph_sqrt * (-d / hl).exp();
                        if hv > rh_out[idx] {
                            rh_out[idx] = hv;
                        }
                    }
                }
            }
        }
    }
}

fn box_blur_1d_h(src: &[f64], dst: &mut [f64], rows: usize, cols: usize, r: usize) {
    let win = (2 * r + 1) as f64;
    let inv = 1.0 / win;
    let max_c = cols - 1;
    for row in 0..rows {
        let base = row * cols;
        let first = src[base];
        let last = src[base + max_c];
        let mut sum = first * (r + 1) as f64;
        for c in 1..=r {
            sum += src[base + c.min(max_c)];
        }
        for c in 0..cols {
            dst[base + c] = sum * inv;
            let rem = if c >= r { src[base + (c - r)] } else { first };
            let add_idx = c + r + 1;
            let add = if add_idx <= max_c {
                src[base + add_idx]
            } else {
                last
            };
            sum += add - rem;
        }
    }
}

fn box_blur_1d_v(src: &[f64], dst: &mut [f64], rows: usize, cols: usize, r: usize) {
    let win = (2 * r + 1) as f64;
    let inv = 1.0 / win;
    let max_r = rows - 1;
    for col in 0..cols {
        let first = src[col];
        let last = src[max_r * cols + col];
        let mut sum = first * (r + 1) as f64;
        for row in 1..=r {
            sum += src[row.min(max_r) * cols + col];
        }
        for row in 0..rows {
            dst[row * cols + col] = sum * inv;
            let rem = if row >= r {
                src[(row - r) * cols + col]
            } else {
                first
            };
            let add_idx = row + r + 1;
            let add = if add_idx <= max_r {
                src[add_idx * cols + col]
            } else {
                last
            };
            sum += add - rem;
        }
    }
}

/// Fast separable 2D Gaussian blur with clamp-to-edge boundaries.
pub(crate) fn gaussian_blur_2d(
    src: &[f64],
    dst: &mut [f64],
    tmp: &mut Vec<f64>,
    rows: usize,
    cols: usize,
    sigma: f64,
) {
    let n = rows * cols;
    assert_eq!(src.len(), n);
    assert_eq!(dst.len(), n);
    if sigma <= 0.15 || rows < 2 || cols < 2 {
        dst.copy_from_slice(src);
        return;
    }
    if sigma > 8.0 {
        let box_r = (sigma - 0.5).round().max(1.0) as usize;
        tmp.resize(n, 0.0);
        dst.copy_from_slice(src);
        for _ in 0..3 {
            box_blur_1d_h(dst, tmp, rows, cols, box_r);
            box_blur_1d_v(tmp, dst, rows, cols, box_r);
        }
        return;
    }
    let radius = ((sigma * 3.0).ceil() as usize).clamp(1, 24);
    let mut kernel = [0.0_f64; 49];
    let mut ksum = 0.0_f64;
    let inv2s2 = 0.5 / (sigma * sigma);
    for d in 0..=radius {
        let w = (-(d as f64 * d as f64) * inv2s2).exp();
        kernel[radius + d] = w;
        kernel[radius - d] = w;
        ksum += if d == 0 { w } else { 2.0 * w };
    }
    for w in &mut kernel[..=(2 * radius)] {
        *w /= ksum;
    }

    tmp.resize(n, 0.0);
    let ri = radius as isize;
    let ci_max = cols as isize - 1;
    for r in 0..rows {
        let row_off = r * cols;
        for c in 0..cols {
            let mut acc = 0.0;
            for k in -ri..=ri {
                let cc = (c as isize + k).clamp(0, ci_max) as usize;
                acc += src[row_off + cc] * kernel[(k + ri) as usize];
            }
            tmp[row_off + c] = acc;
        }
    }
    let ri_max = rows as isize - 1;
    for r in 0..rows {
        for c in 0..cols {
            let mut acc = 0.0;
            for k in -ri..=ri {
                let rr = (r as isize + k).clamp(0, ri_max) as usize;
                acc += tmp[rr * cols + c] * kernel[(k + ri) as usize];
            }
            dst[r * cols + c] = acc;
        }
    }
}

/// Bilinear lookup in pixel coordinates `(px, py)` over a `rows × cols` grid.
#[inline]
pub(crate) fn sample_bilinear(grid: &[f64], rows: usize, cols: usize, px: f64, py: f64) -> f64 {
    let x = px.clamp(0.0, (cols.saturating_sub(1)) as f64 - 1e-6);
    let y = py.clamp(0.0, (rows.saturating_sub(1)) as f64 - 1e-6);
    let ix = (x as usize).min(cols.saturating_sub(2));
    let iy = (y as usize).min(rows.saturating_sub(2));
    let fx = x - ix as f64;
    let fy = y - iy as f64;
    let i0 = iy * cols + ix;
    let i1 = i0 + cols;
    let top = grid[i0] + fx * (grid[i0 + 1] - grid[i0]);
    let bot = grid[i1] + fx * (grid[i1 + 1] - grid[i1]);
    top + fy * (bot - top)
}

/// Rasterize weighted segments `(p0_px, p1_px, w0, w1)` onto `grid` via max-splatting.
pub(crate) fn rasterize_segments(
    segs: &[([f64; 2], [f64; 2], f64, f64)],
    grid: &mut [f64],
    rows: usize,
    cols: usize,
) {
    grid.fill(0.0);
    if rows == 0 || cols == 0 {
        return;
    }
    let max_x = (cols - 1) as isize;
    let max_y = (rows - 1) as isize;
    for &(a, b, w0, w1) in segs {
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let steps = ((len * 2.0).ceil() as usize).max(1);
        for k in 0..=steps {
            let t = k as f64 / steps as f64;
            let px = (a[0] + t * (b[0] - a[0])).round() as isize;
            let py = (a[1] + t * (b[1] - a[1])).round() as isize;
            if px >= 0 && px <= max_x && py >= 0 && py <= max_y {
                let w = w0 + t * (w1 - w0);
                let slot = &mut grid[(py as usize) * cols + (px as usize)];
                if w > *slot {
                    *slot = w;
                }
            }
        }
    }
}

/// Exact `O(rows * cols)` 2D Euclidean distance transform (Felzenszwalb & Huttenlocher 2012)
/// returning Euclidean pixel distance `scratch.edt_dist` and flat cell index `scratch.edt_src` of
/// the nearest `true` cell in `mask`.
pub(crate) fn exact_edt_2d(
    mask: &[bool],
    rows: usize,
    cols: usize,
    scratch: &mut GridScratch,
) -> bool {
    scratch.edt_mask.clear();
    scratch.edt_mask.extend_from_slice(mask);
    exact_edt_from_scratch_mask(rows, cols, scratch)
}

fn exact_edt_from_scratch_mask(rows: usize, cols: usize, scratch: &mut GridScratch) -> bool {
    const INF: f64 = 1e18;
    let n = rows * cols;
    if scratch.edt_mask.len() < n || !scratch.edt_mask[..n].iter().any(|&b| b) {
        return false;
    }
    scratch.edt_col_d2.resize(n, INF);
    scratch.edt_col_y.resize(n, 0);
    let max_dim = rows.max(cols);
    scratch.edt_v.resize(max_dim + 1, 0);
    scratch.edt_z.resize(max_dim + 2, 0.0);

    // Pass 1: 1D squared distance along each column `c`
    for c in 0..cols {
        let mut k_env: isize = -1;
        for r in 0..rows {
            if scratch.edt_mask[r * cols + c] {
                while k_env >= 1 {
                    let vk = scratch.edt_v[k_env as usize] as f64;
                    let vk1 = scratch.edt_v[(k_env - 1) as usize] as f64;
                    let rf = r as f64;
                    let s = 0.5 * (rf + vk);
                    let s_prev = 0.5 * (vk + vk1);
                    if s <= s_prev {
                        k_env -= 1;
                    } else {
                        break;
                    }
                }
                k_env += 1;
                scratch.edt_v[k_env as usize] = r;
                scratch.edt_z[k_env as usize] = if k_env == 0 {
                    f64::NEG_INFINITY
                } else {
                    0.5 * (r as f64 + scratch.edt_v[(k_env - 1) as usize] as f64)
                };
                scratch.edt_z[(k_env + 1) as usize] = f64::INFINITY;
            }
        }
        if k_env < 0 {
            for r in 0..rows {
                scratch.edt_col_d2[r * cols + c] = INF;
                scratch.edt_col_y[r * cols + c] = 0;
            }
        } else {
            let mut k = 0usize;
            for r in 0..rows {
                while scratch.edt_z[k + 1] < r as f64 {
                    k += 1;
                }
                let src_r = scratch.edt_v[k];
                let dr = r as f64 - src_r as f64;
                scratch.edt_col_d2[r * cols + c] = dr * dr;
                scratch.edt_col_y[r * cols + c] = src_r as u32;
            }
        }
    }

    // Pass 2: 1D lower envelope of parabolas `(x - c)^2 + col_d2[r, c]` along each row `r`
    scratch.edt_dist.resize(n, 0.0);
    scratch.edt_src.resize(n, 0);
    for r in 0..rows {
        let row_off = r * cols;
        let mut k_env: isize = -1;
        for c in 0..cols {
            let fc = scratch.edt_col_d2[row_off + c];
            if fc >= INF * 0.5 {
                continue;
            }
            while k_env >= 0 {
                let vk = scratch.edt_v[k_env as usize];
                let fvk = scratch.edt_col_d2[row_off + vk];
                let cf = c as f64;
                let vkf = vk as f64;
                let s = ((fc + cf * cf) - (fvk + vkf * vkf)) / (2.0 * (cf - vkf));
                if k_env > 0 && s <= scratch.edt_z[k_env as usize] {
                    k_env -= 1;
                } else {
                    scratch.edt_z[(k_env + 1) as usize] = s;
                    break;
                }
            }
            k_env += 1;
            scratch.edt_v[k_env as usize] = c;
            if k_env == 0 {
                scratch.edt_z[0] = f64::NEG_INFINITY;
            }
            scratch.edt_z[(k_env + 1) as usize] = f64::INFINITY;
        }
        let mut k = 0usize;
        for c in 0..cols {
            while scratch.edt_z[k + 1] < c as f64 {
                k += 1;
            }
            let src_c = scratch.edt_v[k];
            let src_r = scratch.edt_col_y[row_off + src_c] as usize;
            let dc = c as f64 - src_c as f64;
            let d2 = dc * dc + scratch.edt_col_d2[row_off + src_c];
            scratch.edt_dist[row_off + c] = d2.max(0.0).sqrt();
            scratch.edt_src[row_off + c] = (src_r * cols + src_c) as u32;
        }
    }
    true
}

/// Bucketed EDT max projection of `eval_fn(dist_px, source_val, dir_cos)` without branch seams.
pub(crate) fn profile_max_edt(
    field: &[f64],
    nx: &[f64],
    ny: &[f64],
    rows: usize,
    cols: usize,
    buckets: usize,
    scratch: &mut GridScratch,
    out: &mut [f64],
    eval_fn: impl Fn(f64, f64, f64) -> f64,
) {
    let n = rows * cols;
    out.fill(0.0);
    let fmax = field.iter().copied().fold(0.0_f64, f64::max);
    if fmax <= 1e-9 || buckets == 0 {
        return;
    }
    scratch.edt_mask.resize(n, false);
    for b in 0..buckets {
        let lo = fmax * (b as f64 / buckets as f64);
        let hi = fmax * ((b + 1) as f64 / buckets as f64);
        let mut any = false;
        for i in 0..n {
            let hit = field[i] > lo && field[i] <= hi + 1e-12;
            scratch.edt_mask[i] = hit;
            any |= hit;
        }
        if !any || !exact_edt_from_scratch_mask(rows, cols, scratch) {
            continue;
        }
        for r in 0..rows {
            let row_off = r * cols;
            for c in 0..cols {
                let idx = row_off + c;
                let d = scratch.edt_dist[idx];
                let src_idx = scratch.edt_src[idx] as usize;
                let src_r = src_idx / cols;
                let src_c = src_idx % cols;
                let cos = if d > 1e-9 {
                    ((c as f64 - src_c as f64) * nx[idx] + (r as f64 - src_r as f64) * ny[idx]) / d
                } else {
                    0.0
                };
                let val = eval_fn(d, field[src_idx], cos);
                if val > out[idx] {
                    out[idx] = val;
                }
            }
        }
    }
}

/// Barnes (2014) priority-flood depression fill + Freeman/Quinn MFD (`p_exp = 1.25`) drainage
/// accumulation into `scratch.area` and `scratch.slope`.
pub(crate) fn priority_flood_mfd(
    h: &[f64],
    rows: usize,
    cols: usize,
    eps: f64,
    p_exp: f64,
    scratch: &mut GridScratch,
) {
    let n = rows * cols;
    scratch.filled.resize(n, 0.0);
    scratch.recv.resize(n, -1);
    scratch.seen = BitSet::new(n);
    while scratch.heap.pop().is_some() {}

    for r in 0..rows {
        for c in 0..cols {
            if r == 0 || c == 0 || r == rows - 1 || c == cols - 1 {
                let i = r * cols + c;
                scratch.filled[i] = h[i];
                scratch.recv[i] = -1;
                scratch.seen.add(i);
                scratch.heap.push(i as u32, [h[i]]);
            }
        }
    }

    let ri_max = rows as isize;
    let ci_max = cols as isize;
    while let Some((cell_u32, _)) = scratch.heap.pop() {
        let cell = cell_u32 as usize;
        let cx = (cell % cols) as isize;
        let cy = (cell / cols) as isize;
        let fc = scratch.filled[cell];
        for d in 0..8 {
            let xx = cx + DX[d];
            let yy = cy + DY[d];
            if xx < 0 || yy < 0 || xx >= ci_max || yy >= ri_max {
                continue;
            }
            let j = (yy as usize) * cols + (xx as usize);
            if !scratch.seen.add(j) {
                continue;
            }
            let floor_v = fc + eps;
            let fj = h[j].max(floor_v);
            scratch.filled[j] = fj;
            scratch.recv[j] = cell as i32;
            scratch.heap.push(j as u32, [fj]);
        }
    }

    let _ = scratch.radix.order_into(
        &[NumericKey::Float(&scratch.filled)],
        Direction::Descending,
        &mut scratch.order,
    );

    scratch.area.clear();
    scratch.area.resize(n, 1.0);
    scratch.slope.clear();
    scratch.slope.resize(n, 0.0);

    for pos in 0..n {
        let i = scratch.order[pos];
        let c = i % cols;
        let r = i / cols;
        if r == 0 || c == 0 || r == rows - 1 || c == cols - 1 {
            continue;
        }
        let fi = scratch.filled[i];
        let mut w = [0.0_f64; 8];
        let mut j_idx = [0usize; 8];
        let mut w_sum = 0.0_f64;
        let mut s_max = 0.0_f64;
        for d in 0..8 {
            let j = ((r as isize + DY[d]) as usize) * cols + ((c as isize + DX[d]) as usize);
            j_idx[d] = j;
            let diff = fi - scratch.filled[j];
            if diff > 0.0 {
                let sl = diff / DIST8[d];
                if sl > s_max {
                    s_max = sl;
                }
                let wd = CONTOUR8[d] * sl.powf(p_exp);
                w[d] = wd;
                w_sum += wd;
            }
        }
        scratch.slope[i] = s_max;
        if w_sum > 1e-18 {
            let share = scratch.area[i] / w_sum;
            for d in 0..8 {
                if w[d] > 0.0 {
                    scratch.area[j_idx[d]] += share * w[d];
                }
            }
        } else {
            let fallback = scratch.recv[i];
            if fallback >= 0 {
                scratch.area[fallback as usize] += scratch.area[i];
            }
        }
    }
}

/// Coupled hillslope diffusion + hardness-modulated MFD stream-power channel incision.
#[expect(
    clippy::too_many_arguments,
    reason = "Coupled stream-power solver takes height buffer, rock hardness, grid dimensions, incision rate, hillslope diffusion, iteration count, and reusable HPC scratch"
)]
pub fn evolve_stream_power(
    h: &mut [f64],
    hardness: &[f64],
    rows: usize,
    cols: usize,
    kappa: f64,
    diffusion: f64,
    iters: usize,
    scratch: &mut GridScratch,
) {
    let n = rows * cols;
    if n == 0 || iters == 0 {
        return;
    }
    scratch.erosion.resize(n, 0.0);
    scratch.blur_a.resize(n, 0.0);
    for _ in 0..iters {
        if diffusion > 0.0 {
            let mut blur_dst = std::mem::take(&mut scratch.blur_a);
            let mut blur_tmp = std::mem::take(&mut scratch.blur_b);
            gaussian_blur_2d(h, &mut blur_dst, &mut blur_tmp, rows, cols, 1.8);
            for i in 0..n {
                h[i] += diffusion * (blur_dst[i] - h[i]);
            }
            scratch.blur_a = blur_dst;
            scratch.blur_b = blur_tmp;
        }
        scratch.drainage(h, rows, cols);
        scratch.sp_buf.clear();
        scratch.sp_buf.reserve(n);
        for i in 0..n {
            scratch
                .sp_buf
                .push(scratch.area[i].sqrt() * scratch.slope[i]);
        }
        // 99.5th percentile stream power over active sloped cells (frame-clip invariant)
        let stride = (n / 3072).max(1);
        let mut sub: Vec<f64> = scratch
            .sp_buf
            .iter()
            .step_by(stride)
            .copied()
            .filter(|&v| v > 1e-12)
            .collect();
        if sub.len() < 24 {
            sub.clear();
            sub.extend(scratch.sp_buf.iter().copied().filter(|&v| v > 1e-12));
        }
        // hpc-exempt: small (~2048 element) subsampled percentile normalization.
        let p995 = if sub.is_empty() {
            1.0
        } else {
            sub.sort_unstable_by(f64::total_cmp);
            sub[((sub.len().saturating_sub(1) as f64 * 0.995).round() as usize)
                .min(sub.len().saturating_sub(1))]
            .max(1e-12)
        };

        for i in 0..n {
            let sp = (scratch.sp_buf[i] / p995).clamp(0.0, 3.0);
            scratch.erosion[i] = kappa * sp * (1.0 - 0.80 * hardness[i].clamp(0.0, 1.0));
        }
        let mut e_blur = std::mem::take(&mut scratch.blur_a);
        let mut blur_tmp = std::mem::take(&mut scratch.blur_b);
        gaussian_blur_2d(
            &scratch.erosion,
            &mut e_blur,
            &mut blur_tmp,
            rows,
            cols,
            1.6,
        );
        for i in 0..n {
            h[i] -= 0.40 * scratch.erosion[i] + 0.60 * e_blur[i];
        }
        scratch.blur_a = e_blur;
        scratch.blur_b = blur_tmp;
    }
}

/// Angle-of-repose thermal talus slumping: harder rock (`hardness -> 1`) holds sheer cliffs while
/// softer material slumps downslope into concave talus skirts.
#[expect(
    clippy::too_many_arguments,
    reason = "Angle-of-repose talus solver reads height buffer, rock hardness, dimensions, base talus slope, hardness boost, relaxation rate, iteration count, and scratch"
)]
pub fn talus_relax(
    h: &mut [f64],
    hardness: &[f64],
    rows: usize,
    cols: usize,
    base_talus: f64,
    hard_boost: f64,
    rate: f64,
    iters: usize,
    scratch: &mut GridScratch,
) {
    let n = rows * cols;
    if rows < 3 || cols < 3 || iters == 0 {
        return;
    }
    scratch.talus_delta.resize(n, 0.0);
    for _ in 0..iters {
        scratch.talus_delta.fill(0.0);
        for r in 1..(rows - 1) {
            for c in 1..(cols - 1) {
                let i = r * cols + c;
                let crit = base_talus * (1.0 + hard_boost * hardness[i].clamp(0.0, 1.0));
                let mut max_ex = 0.0_f64;
                let mut sum_ex = 0.0_f64;
                let mut ex = [0.0_f64; 8];
                let mut j_idx = [0usize; 8];
                for d in 0..8 {
                    let j =
                        ((r as isize + DY[d]) as usize) * cols + ((c as isize + DX[d]) as usize);
                    j_idx[d] = j;
                    let diff = (h[i] - h[j]) - crit * DIST8[d];
                    if diff > 0.0 {
                        ex[d] = diff;
                        sum_ex += diff;
                        if diff > max_ex {
                            max_ex = diff;
                        }
                    }
                }
                if sum_ex > 1e-12 {
                    let mv = 0.5 * rate * max_ex;
                    scratch.talus_delta[i] -= mv;
                    for d in 0..8 {
                        if ex[d] > 0.0 {
                            scratch.talus_delta[j_idx[d]] += mv * (ex[d] / sum_ex);
                        }
                    }
                }
            }
        }
        for i in 0..n {
            h[i] += scratch.talus_delta[i];
        }
    }
}

/// Precomputed 2D physical relief patch for one active landform over `bounds`, supporting O(1)
/// C¹ Catmull-Rom bicubic sampling and optional low-pass parent subtraction on local maps.
pub(crate) struct PhysicalPatch {
    pub bounds: Bounds,
    pub cols: usize,
    pub rows: usize,
    inv_dx: f64,
    inv_dy: f64,
    /// Signed elevation displacement in metres (or platform height above base for `Platform`).
    pub heights: Vec<f32>,
    /// Optional `[0, 1]` platform occupancy weight (`Some` for `Escarpments` / `Platform`).
    pub weights: Option<Vec<f32>>,
    /// Optional low-pass smoothed heights at `parent_resolved_m` for local-map band-pass handoff.
    pub coarse_heights: Option<Vec<f32>>,
}

impl PhysicalPatch {
    pub fn new(
        bounds: Bounds,
        cols: usize,
        rows: usize,
        heights: Vec<f32>,
        weights: Option<Vec<f32>>,
        coarse_heights: Option<Vec<f32>>,
    ) -> Self {
        let inv_dx = (cols.saturating_sub(1) as f64) / (bounds.2 - bounds.0).max(1e-6);
        let inv_dy = (rows.saturating_sub(1) as f64) / (bounds.3 - bounds.1).max(1e-6);
        Self {
            bounds,
            cols,
            rows,
            inv_dx,
            inv_dy,
            heights,
            weights,
            coarse_heights,
        }
    }

    #[inline]
    fn get(buf: &[f32], cols: usize, rows: usize, c: isize, r: isize) -> f64 {
        let cc = c.clamp(0, cols as isize - 1) as usize;
        let rr = r.clamp(0, rows as isize - 1) as usize;
        f64::from(buf[rr * cols + cc])
    }

    #[inline]
    fn catmull_rom(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
        let t2 = t * t;
        let t3 = t2 * t;
        0.5 * ((2.0 * p1)
            + (-p0 + p2) * t
            + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
            + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
    }

    fn bicubic_in(&self, buf: &[f32], p: Point) -> f64 {
        if p[0] <= self.bounds.0
            || p[0] >= self.bounds.2
            || p[1] <= self.bounds.1
            || p[1] >= self.bounds.3
            || self.cols < 2
            || self.rows < 2
        {
            return 0.0;
        }
        let u = (p[0] - self.bounds.0) * self.inv_dx;
        let v = (p[1] - self.bounds.1) * self.inv_dy;
        let i = (u.floor() as isize).min(self.cols as isize - 2);
        let j = (v.floor() as isize).min(self.rows as isize - 2);
        let fx = u - i as f64;
        let fy = v - j as f64;
        let mut r_vals = [0.0; 4];
        for dy in -1..=2 {
            r_vals[(dy + 1) as usize] = Self::catmull_rom(
                Self::get(buf, self.cols, self.rows, i - 1, j + dy),
                Self::get(buf, self.cols, self.rows, i, j + dy),
                Self::get(buf, self.cols, self.rows, i + 1, j + dy),
                Self::get(buf, self.cols, self.rows, i + 2, j + dy),
                fx,
            );
        }
        let val = Self::catmull_rom(r_vals[0], r_vals[1], r_vals[2], r_vals[3], fy);
        // Prevent Catmull-Rom undershoot below zero on positive-only reliefs at apron toes.
        let c00 = Self::get(buf, self.cols, self.rows, i, j);
        let c10 = Self::get(buf, self.cols, self.rows, i + 1, j);
        let c01 = Self::get(buf, self.cols, self.rows, i, j + 1);
        let c11 = Self::get(buf, self.cols, self.rows, i + 1, j + 1);
        if c00 >= 0.0 && c10 >= 0.0 && c01 >= 0.0 && c11 >= 0.0 {
            val.max(0.0)
        } else {
            val
        }
    }

    #[inline]
    pub fn sample_height(&self, p: Point) -> f64 {
        self.bicubic_in(&self.heights, p)
    }

    #[inline]
    pub fn sample_weight(&self, p: Point) -> f64 {
        match &self.weights {
            Some(w) => self.bicubic_in(w, p).clamp(0.0, 1.0),
            None => 0.0,
        }
    }

    #[inline]
    pub fn sample_local_residual(&self, p: Point) -> f64 {
        match &self.coarse_heights {
            Some(coarse) => self.bicubic_in(&self.heights, p) - self.bicubic_in(coarse, p),
            None => 0.0,
        }
    }
}

impl GridScratch {
    /// Accumulate contributing area in cells and measure slope after depression filling.
    pub fn drainage(&mut self, heights: &[f64], rows: usize, cols: usize) {
        priority_flood_mfd(heights, rows, cols, 1e-7, 1.25, self);
    }

    pub fn filled_heights(&self) -> &[f64] {
        &self.filled
    }
}

#[cfg(test)]
mod experiments {
    use super::*;

    #[test]
    fn resistant_ridges_lose_less_height_and_talus_lowers_a_peak() {
        let mut scratch = GridScratch::default();
        let mut soft = [0.; 25];
        soft[12] = 1.;
        let mut hard = soft;
        evolve_stream_power(&mut soft, &[0.; 25], 5, 5, 0.05, 0., 1, &mut scratch);
        evolve_stream_power(&mut hard, &[1.; 25], 5, 5, 0.05, 0., 1, &mut scratch);
        assert!(hard[12] > soft[12]);
        talus_relax(&mut hard, &[0.; 25], 5, 5, 0.1, 1., 0.3, 1, &mut scratch);
        assert!(hard[12] < soft[12] && hard[11] > soft[11]);
    }
}
