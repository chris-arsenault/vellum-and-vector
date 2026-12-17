//! V2 relief patches sample the shared numerical grid operations.
use crate::spatial::Point;
pub use atlas_hpc::grid::{
    exact_edt_2d, gaussian_blur_2d, lerp, norm01_active, norm01_into, profile_max_edt,
    rasterize_segments, sample_bilinear, smoothstep, talus_relax, vector_ridge_hardness,
    GridScratch,
};
use atlas_map::Bounds;

/// The V2 relief model uses the original calibrated solver settings.
#[expect(
    clippy::too_many_arguments,
    reason = "Keep the V2 call signature for existing synthesizers"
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
    let model = atlas_hpc::grid::StreamPower {
        kappa,
        diffusion,
        area_exponent: 0.5,
        quantile: 0.995,
        limit: 3.0,
        resistance: 0.80,
        diffusion_sigma: 1.8,
        erosion_sigma: 1.6,
        spread: 0.60,
    };
    atlas_hpc::grid::evolve_stream_power(h, hardness, [rows, cols], model, iters, scratch);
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
    /// The heights as far as the parent map already shows them, so a child adds only the rest.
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
