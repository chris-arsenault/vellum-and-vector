//! What ice or water did to the ground over the ages, held as fields on the drainage
//! stations: how far the surface moved, what was laid down, and the texture of the work
//! below the spacing of the stations. A terrain reads the whole field at any point, so a
//! region refined inside the world sees the same reshaped ground.
use crate::chance::{Chance, Fractal, FractalShape};
use crate::spatial::Point;
use atlas_map::{
    spatial::{AreaMask, SpatialKernel},
    Bounds, Geometry, Position,
};
pub use crate::materials::Deposit;
use serde::{Deserialize, Serialize};
use std::rc::Rc;

/// The kind of relief the work left below the spacing of the stations.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Texture {
    None,
    /// Running water's branching valleys worn into uplands.
    Dissection,
    /// Solution pits and hollows on soluble rock.
    Karst,
    /// Ice-scoured knobs and rock basins.
    Scour,
    /// Ice-moulded till ridges.
    Drumlins,
}
/// The lattice of a map's drainage stations as a field reads it: one value per station
/// cell, blended between cell centres and joined across the seam of a wrapping world.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(super) struct StationGrid {
    pub bounds: Bounds,
    pub cols: usize,
    pub rows: usize,
    /// Width of a world whose longitude wraps, when the grid covers it all.
    pub wrap: Option<f64>,
}
impl StationGrid {
    pub fn full_wrap(&self) -> bool {
        self.wrap
            .is_some_and(|w| (self.bounds.2 - self.bounds.0 - w).abs() < 1.)
    }
    pub fn step(&self) -> Point {
        [
            (self.bounds.2 - self.bounds.0) / self.cols as f64,
            (self.bounds.3 - self.bounds.1) / self.rows as f64,
        ]
    }
    /// The four stations around `p` and their weights; none off the grid.
    pub fn around(&self, mut p: Point) -> Option<[(usize, f64); 4]> {
        let [sx, sy] = self.step();
        if let Some(w) = self.wrap {
            p[0] = self.bounds.0 + (p[0] - self.bounds.0).rem_euclid(w);
        }
        let fx = (p[0] - self.bounds.0) / sx - 0.5;
        let fy = (p[1] - self.bounds.1) / sy - 0.5;
        if !(fx > -1. && fy > -1. && fx < self.cols as f64 && fy < self.rows as f64) {
            return None;
        }
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let full_wrap = self.full_wrap();
        let col = |x: f64| {
            let x = x as isize;
            if full_wrap {
                x.rem_euclid(self.cols as isize) as usize
            } else {
                x.clamp(0, self.cols as isize - 1) as usize
            }
        };
        let row = |y: f64| (y as isize).clamp(0, self.rows as isize - 1) as usize;
        let at = |x: f64, y: f64| row(y) * self.cols + col(x);
        Some([
            (at(x0, y0), (1. - tx) * (1. - ty)),
            (at(x0 + 1., y0), tx * (1. - ty)),
            (at(x0, y0 + 1.), (1. - tx) * ty),
            (at(x0 + 1., y0 + 1.), tx * ty),
        ])
    }
    /// `values` blended at `p`; zero off the grid.
    pub fn blend(&self, values: &[f32], p: Point) -> f64 {
        self.around(p).map_or(0., |c| {
            c.iter().map(|&(i, w)| f64::from(values[i]) * w).sum()
        })
    }
}
/// Localized fine-resolution river/gorge/alluvial patch overlaid smoothly over the
/// coarse watershed station grid inside adaptive detail bands.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct FinePatch {
    pub(super) grid: StationGrid,
    /// Smooth `[0..1]` blend weight (`0.` at patch rim, `1.` inside valley corridor).
    pub(super) weight: Vec<f32>,
    pub(super) moved: Vec<f32>,
    pub(super) laid: Vec<f32>,
    pub(super) deposit: Vec<Option<Deposit>>,
    pub(super) relief: Vec<f32>,
    pub(super) texture: Vec<Texture>,
}

/// Fields over the drainage stations of a map: one value per station centre, plus sparse
/// fine patches along adaptive river corridors.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reshaping {
    #[serde(flatten)]
    pub(super) grid: StationGrid,
    pub seed: u64,
    /// Metres the surface moved: below zero where worn down, above where built up.
    pub moved: Vec<f32>,
    /// Metres of material laid down, and what it is.
    pub laid: Vec<f32>,
    pub deposit: Vec<Option<Deposit>>,
    /// Metres of relief the work left below station spacing, and its kind.
    pub relief: Vec<f32>,
    pub texture: Vec<Texture>,
    /// Sparse fine valley/gorge/floodplain patches along adaptive corridors.
    #[serde(default)]
    pub(super) patches: Vec<FinePatch>,
    /// Ground an author protected from reshaping, and the footprint reshaping was
    /// confined to, if any: the ground there stays exactly as it was.
    #[serde(default)]
    pub protected: Vec<Geometry>,
    #[serde(default)]
    pub footprint: Option<Geometry>,
}
impl Reshaping {
    pub fn empty(bounds: Bounds, cols: usize, rows: usize, wrap: Option<f64>, seed: u64) -> Self {
        let n = cols * rows;
        Self {
            grid: StationGrid {
                bounds,
                cols,
                rows,
                wrap,
            },
            seed,
            moved: vec![0.; n],
            laid: vec![0.; n],
            deposit: vec![None; n],
            relief: vec![0.; n],
            texture: vec![Texture::None; n],
            patches: vec![],
            protected: vec![],
            footprint: None,
        }
    }
    /// What was laid down at `p`, and how thick, where anything was.
    pub fn deposit_at(&self, p: Point) -> Option<(Deposit, f64)> {
        for patch in &self.patches {
            let q = normalize_for_patch(p, patch.grid.bounds, self.grid.wrap);
            if !crate::spatial::contains(patch.grid.bounds, q) {
                continue;
            }
            let w = patch.grid.blend(&patch.weight, q);
            if w <= 0.45 {
                continue;
            }
            if let Some(c) = patch.grid.around(q) {
                if let Some(&(i, _)) = c.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
                    let thickness = patch.grid.blend(&patch.laid, q);
                    if let Some(dep) = patch.deposit[i].filter(|_| thickness > 0.1) {
                        return Some((dep, thickness));
                    }
                }
            }
        }
        let c = self.grid.around(p)?;
        let (i, _) = *c.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let thickness = self.grid.blend(&self.laid, p);
        self.deposit[i]
            .filter(|_| thickness > 0.1)
            .map(|d| (d, thickness))
    }
    /// Sample net elevation displacement (metres) at `p`, including any fine corridor patches.
    pub fn moved_at(&self, p: Point) -> f64 {
        let mut out = self.grid.blend(&self.moved, p);
        for patch in &self.patches {
            let q = normalize_for_patch(p, patch.grid.bounds, self.grid.wrap);
            if !crate::spatial::contains(patch.grid.bounds, q) {
                continue;
            }
            let w = patch.grid.blend(&patch.weight, q).clamp(0., 1.);
            if w > 0. {
                let fine = patch.grid.blend(&patch.moved, q);
                out = crate::spatial::mix(out, fine, w);
            }
        }
        out
    }
    /// Sample relief amplitude and texture kind at `p`, including fine corridor patches.
    fn relief_at(&self, p: Point) -> (f64, Texture) {
        for patch in &self.patches {
            let q = normalize_for_patch(p, patch.grid.bounds, self.grid.wrap);
            if !crate::spatial::contains(patch.grid.bounds, q) {
                continue;
            }
            let w = patch.grid.blend(&patch.weight, q).clamp(0., 1.);
            if w > 0.45 {
                if let Some(c) = patch.grid.around(q) {
                    if let Some(&(i, _)) = c.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
                        let amp = patch.grid.blend(&patch.relief, q);
                        if patch.texture[i] != Texture::None && amp > 0.1 {
                            return (amp, patch.texture[i]);
                        }
                    }
                }
            }
        }
        let Some(c) = self.grid.around(p) else {
            return (0., Texture::None);
        };
        let Some(&(i, _)) = c.iter().max_by(|a, b| a.1.total_cmp(&b.1)) else {
            return (0., Texture::None);
        };
        (self.grid.blend(&self.relief, p), self.texture[i])
    }
    /// Compose a child's reshaping over its immediate parent's reshaping as a pure residual
    /// height delta (`envelope(parent, child) - parent`) while carrying forward parent glacial
    /// and fluvial deposits for `Soils`. Since every child map's captured parent `Surface`
    /// already includes the parent's reshaping, storing only the newly resolved residual avoids
    /// double-carving trunk valleys or glacial shields at any zoom depth while preserving fine
    /// newly incised tributary canyons, cirques, and corridor `FinePatch`es.
    pub fn compose_over(parent: &Self, mut local: Self) -> Self {
        let [sx, sy] = local.grid.step();
        let cols = local.grid.cols;
        let rows = local.grid.rows;
        for row in 0..rows {
            let y = local.grid.bounds.1 + (row as f64 + 0.5) * sy;
            for col in 0..cols {
                let x = local.grid.bounds.0 + (col as f64 + 0.5) * sx;
                let p = [x, y];
                let i = row * cols + col;
                let pm = parent.moved_at(p);
                let lm = f64::from(local.moved[i]);
                let total = pm.min(0.).min(lm.min(0.)) + pm.max(0.).max(lm.max(0.));
                local.moved[i] = (total - pm) as f32;
                let (pr, _) = parent.relief_at(p);
                let extra_r = (f64::from(local.relief[i]) - pr).max(0.);
                local.relief[i] = extra_r as f32;
                if extra_r <= 0.05 {
                    local.texture[i] = Texture::None;
                }
                if let Some((pdep, plaid)) = parent.deposit_at(p) {
                    if local.deposit[i].is_none() || plaid > f64::from(local.laid[i]) {
                        local.deposit[i] = Some(pdep);
                        local.laid[i] = plaid as f32;
                    }
                }
            }
        }
        for patch in &mut local.patches {
            let [psx, psy] = patch.grid.step();
            let pcols = patch.grid.cols;
            let prows = patch.grid.rows;
            for row in 0..prows {
                let y = patch.grid.bounds.1 + (row as f64 + 0.5) * psy;
                for col in 0..pcols {
                    let x = patch.grid.bounds.0 + (col as f64 + 0.5) * psx;
                    let q = [x, y];
                    let idx = row * pcols + col;
                    let pm = parent.moved_at(q);
                    let lm = f64::from(patch.moved[idx]);
                    let total = pm.min(0.).min(lm.min(0.)) + pm.max(0.).max(lm.max(0.));
                    patch.moved[idx] = (total - pm) as f32;
                    let (pr, _) = parent.relief_at(q);
                    let extra_r = (f64::from(patch.relief[idx]) - pr).max(0.);
                    patch.relief[idx] = extra_r as f32;
                    if extra_r <= 0.05 {
                        patch.texture[idx] = Texture::None;
                    }
                    if let Some((pdep, plaid)) = parent.deposit_at(q) {
                        if patch.deposit[idx].is_none() || plaid > f64::from(patch.laid[idx]) {
                            patch.deposit[idx] = Some(pdep);
                            patch.laid[idx] = plaid as f32;
                        }
                    }
                }
            }
        }
        local
    }

    /// Crop this reshaping field and its intersecting fine corridor patches to `target`,
    /// preserving the exact station spacing and cell-centre alignment so bilinear samples and
    /// procedural textures match identically inside `target` without carrying whole-world grids.
    pub fn cropped(&self, target: Bounds) -> Self {
        if self.grid.cols <= 4 && self.grid.rows <= 4 {
            return self.clone();
        }
        let [sx, sy] = self.grid.step();
        if sx <= 0. || sy <= 0. {
            return self.clone();
        }
        let b = self.grid.bounds;
        let r0 = (((target.1 - b.1) / sy).floor() as isize - 2)
            .clamp(0, (self.grid.rows as isize - 2).max(0)) as usize;
        let r1 = (((target.3 - b.1) / sy).ceil() as isize + 2).clamp(
            (r0 + 2).min(self.grid.rows) as isize,
            self.grid.rows as isize,
        ) as usize;
        let sub_rows = (r1 - r0).max(1);

        let (c0, sub_cols, sub_wrap) = if let Some(w) = self.grid.wrap {
            let raw_c0 = ((target.0 - b.0) / sx).floor() as isize - 2;
            let raw_c1 = ((target.2 - b.0) / sx).ceil() as isize + 2;
            let span_cols = (raw_c1 - raw_c0).max(2) as usize;
            if self.grid.full_wrap() && span_cols >= self.grid.cols {
                (0isize, self.grid.cols, Some(w))
            } else if span_cols >= self.grid.cols && sub_rows >= self.grid.rows {
                return self.clone();
            } else {
                (raw_c0, span_cols, Some(w))
            }
        } else {
            let c0 = (((target.0 - b.0) / sx).floor() as isize - 2)
                .clamp(0, (self.grid.cols as isize - 2).max(0)) as usize;
            let c1 = (((target.2 - b.0) / sx).ceil() as isize + 2).clamp(
                (c0 + 2).min(self.grid.cols) as isize,
                self.grid.cols as isize,
            ) as usize;
            let cols = (c1 - c0).max(1);
            if cols >= self.grid.cols && sub_rows >= self.grid.rows {
                return self.clone();
            }
            (c0 as isize, cols, None)
        };

        let sub_bounds = Bounds(
            b.0 + c0 as f64 * sx,
            b.1 + r0 as f64 * sy,
            b.0 + (c0 + sub_cols as isize) as f64 * sx,
            b.1 + r1 as f64 * sy,
        );
        let n = sub_cols * sub_rows;
        let mut moved = Vec::with_capacity(n);
        let mut laid = Vec::with_capacity(n);
        let mut deposit = Vec::with_capacity(n);
        let mut relief = Vec::with_capacity(n);
        let mut texture = Vec::with_capacity(n);
        let full_cols = self.grid.cols;
        let full_wrap = self.grid.full_wrap();

        for r in r0..r1 {
            for k in 0..sub_cols {
                let col_idx = c0 + k as isize;
                let src_c = if full_wrap {
                    col_idx.rem_euclid(full_cols as isize) as usize
                } else {
                    col_idx.clamp(0, full_cols as isize - 1) as usize
                };
                let src = r * full_cols + src_c;
                moved.push(self.moved[src]);
                laid.push(self.laid[src]);
                deposit.push(self.deposit[src]);
                relief.push(self.relief[src]);
                texture.push(self.texture[src]);
            }
        }

        let patch_intersects = |pb: Bounds| -> bool {
            let y_ok = pb.1 <= sub_bounds.3 && pb.3 >= sub_bounds.1;
            if !y_ok {
                return false;
            }
            if let Some(w) = sub_wrap {
                let mid = 0.5 * (sub_bounds.0 + sub_bounds.2);
                let p_mid = 0.5 * (pb.0 + pb.2);
                let shift = ((mid - p_mid) / w).round() * w;
                (pb.0 + shift) <= sub_bounds.2 && (pb.2 + shift) >= sub_bounds.0
            } else {
                pb.0 <= sub_bounds.2 && pb.2 >= sub_bounds.0
            }
        };
        let patches = self
            .patches
            .iter()
            .filter(|p| patch_intersects(p.grid.bounds))
            .cloned()
            .collect();
        let protected = self
            .protected
            .iter()
            .filter(|g| patch_intersects(crate::store::geometry_bounds(g)))
            .cloned()
            .collect();

        Self {
            grid: StationGrid {
                bounds: sub_bounds,
                cols: sub_cols,
                rows: sub_rows,
                wrap: sub_wrap,
            },
            seed: self.seed,
            moved,
            laid,
            deposit,
            relief,
            texture,
            patches,
            protected,
            footprint: self.footprint.clone(),
        }
    }
}

fn normalize_for_patch(mut p: Point, patch_bounds: Bounds, wrap: Option<f64>) -> Point {
    if let Some(w) = wrap {
        let mid_x = 0.5 * (patch_bounds.0 + patch_bounds.2);
        p[0] -= ((p[0] - mid_x) / w).round() * w;
    }
    p
}
/// Reads a reshaping at any point, with its textures drawn down to the asking resolution.
pub struct Reshaped<'a> {
    field: &'a Reshaping,
    valleys: Fractal,
    pits: Fractal,
    knobs: Fractal,
    protected: Vec<Rc<dyn AreaMask>>,
    footprint: Option<Rc<dyn AreaMask>>,
}
impl<'a> Reshaped<'a> {
    pub fn new(field: &'a Reshaping, k: &dyn SpatialKernel) -> Result<Self, String> {
        let [sx, sy] = field.grid.step();
        let station = sx.min(sy);
        let draw = Chance::for_seed(field.seed, "reshaped ground");
        Ok(Self {
            protected: field
                .protected
                .iter()
                .map(|g| k.prepare_area(g))
                .collect::<Result<_, _>>()?,
            footprint: field
                .footprint
                .as_ref()
                .map(|g| k.prepare_area(g))
                .transpose()?,
            field,
            valleys: Fractal::new(
                draw.nth(1),
                station * 0.9,
                9,
                2.,
                0.72,
                FractalShape::Ridges,
            )?,
            pits: Fractal::new(
                draw.nth(2),
                station * 0.25,
                6,
                2.,
                0.6,
                FractalShape::Turbulence,
            )?,
            knobs: Fractal::new(draw.nth(3), station * 0.35, 7, 2., 0.7, FractalShape::Fbm)?,
        })
    }
    /// Metres the surface moved at `p`, with its texture down to `fidelity`; none on
    /// protected ground or outside a confining footprint.
    pub fn displacement(&self, p: Point, fidelity: f64) -> Result<f64, String> {
        let here = Geometry::Point {
            coordinates: Position::XY(p),
        };
        for mask in &self.protected {
            if mask.covers(&here)? {
                return Ok(0.);
            }
        }
        if let Some(mask) = &self.footprint {
            if !mask.covers(&here)? {
                return Ok(0.);
            }
        }
        Ok(self.unmasked(p, fidelity))
    }
    fn unmasked(&self, p: Point, fidelity: f64) -> f64 {
        let f = self.field;
        let base = self.sample_grid(&f.grid, (&f.moved, &f.relief, &f.texture), p, fidelity);
        let mut out = base;
        for patch in &f.patches {
            let q = normalize_for_patch(p, patch.grid.bounds, f.grid.wrap);
            if !crate::spatial::contains(patch.grid.bounds, q) {
                continue;
            }
            let w = patch.grid.blend(&patch.weight, q).clamp(0., 1.);
            if w <= 0. {
                continue;
            }
            let fine = self.sample_grid(
                &patch.grid,
                (&patch.moved, &patch.relief, &patch.texture),
                q,
                fidelity,
            );
            out = crate::spatial::mix(out, fine, w);
        }
        out
    }

    fn sample_grid(
        &self,
        grid: &StationGrid,
        (moved_arr, relief_arr, tex_arr): (&[f32], &[f32], &[Texture]),
        p: Point,
        fidelity: f64,
    ) -> f64 {
        let Some(c) = grid.around(p) else { return 0. };
        let moved: f64 = c.iter().map(|&(i, w)| f64::from(moved_arr[i]) * w).sum();
        let mut relief = 0.;
        for &(i, w) in &c {
            let amount = f64::from(relief_arr[i]) * w;
            if amount == 0. {
                continue;
            }
            relief += amount
                * match tex_arr[i] {
                    Texture::None => 0.,
                    // Branching valley floors sit below the ridges between them.
                    Texture::Dissection => self.valleys.sample(p, fidelity) - 1.,
                    Texture::Karst => -self.pits.sample(p, fidelity),
                    Texture::Scour => self.knobs.sample(p, fidelity),
                    Texture::Drumlins => self.knobs.sample([p[0] * 0.4, p[1]], fidelity).max(0.),
                };
        }
        moved + relief
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The field holds a station's value at its centre, blends between stations, and
    /// joins across the seam of a world that wraps.
    #[test]
    fn a_reshaping_reads_between_stations_and_across_the_seam() {
        let k = atlas_spatial::geometry::NativeGeos::new(0.01).unwrap();
        let mut f = Reshaping::empty(Bounds(0., 0., 100., 50.), 10, 5, Some(100.), 1);
        f.moved[2 * 10] = -40.; // first column, middle row
                                // Protected ground keeps its height even beside a moved station.
        f.protected
            .push(atlas_map::regions::rectangle(Bounds(4., 20., 6., 30.)));
        let r = Reshaped::new(&f, &k).unwrap();
        let at = |p: Point| r.displacement(p, 1.).unwrap();
        assert_eq!(at([5., 25.]), 0.);
        assert!((at([5., 31.]) + 16.).abs() < 1e-9);
        assert!((at([10., 25.]) + 20.).abs() < 1e-9);
        // Half a station west of the first column is the seam: half way to the last column.
        assert!((at([0., 25.]) + 20.).abs() < 1e-9);
        assert!((at([100., 25.]) + 20.).abs() < 1e-9);
        assert_eq!(at([5., 500.]), 0.);
    }

    #[test]
    fn cropped_reshaping_matches_samples_across_seam_and_drops_distant_stations() {
        let k = atlas_spatial::geometry::NativeGeos::new(0.01).unwrap();
        let mut full = Reshaping::empty(Bounds(0., 0., 1_000., 500.), 100, 50, Some(1_000.), 77);
        for r in 0..50 {
            for c in 0..100 {
                let i = r * 100 + c;
                full.moved[i] = ((c as f32 * 0.2).sin() * 18.0) - (r as f32 * 0.15);
                full.laid[i] = 3.5;
                full.deposit[i] = Some(Deposit::Alluvium);
                full.relief[i] = 4.0;
                full.texture[i] = Texture::Dissection;
            }
        }
        full.patches.push(FinePatch {
            grid: StationGrid {
                bounds: Bounds(985., 140., 1_015., 180.),
                cols: 6,
                rows: 6,
                wrap: None,
            },
            weight: vec![0.9; 36],
            moved: vec![-28.0; 36],
            laid: vec![6.0; 36],
            deposit: vec![Some(Deposit::Outwash); 36],
            relief: vec![2.5; 36],
            texture: vec![Texture::Dissection; 36],
        });
        full.patches.push(FinePatch {
            grid: StationGrid {
                bounds: Bounds(480., 200., 520., 240.),
                cols: 6,
                rows: 6,
                wrap: None,
            },
            weight: vec![1.0; 36],
            moved: vec![-90.0; 36],
            laid: vec![9.0; 36],
            deposit: vec![Some(Deposit::Till); 36],
            relief: vec![8.0; 36],
            texture: vec![Texture::Scour; 36],
        });

        let target = Bounds(-30., 120., 35., 210.);
        let cropped = full.cropped(target);
        assert!(
            cropped.moved.len() < full.moved.len() / 5,
            "cropped grid retained too many stations: {} vs {}",
            cropped.moved.len(),
            full.moved.len()
        );
        assert_eq!(
            cropped.patches.len(),
            1,
            "distant patch at x=500 must be dropped while seam patch is retained"
        );

        let r_full = Reshaped::new(&full, &k).unwrap();
        let r_crop = Reshaped::new(&cropped, &k).unwrap();
        for p in [[-20., 150.], [0., 160.], [995., 160.], [22., 195.]] {
            assert!((full.moved_at(p) - cropped.moved_at(p)).abs() < 1e-6);
            assert_eq!(full.deposit_at(p), cropped.deposit_at(p));
            let df = r_full.displacement(p, 2.0).unwrap();
            let dc = r_crop.displacement(p, 2.0).unwrap();
            assert!(
                (df - dc).abs() < 1e-6,
                "Reshaped displacement differed at {p:?}: {df} vs {dc}"
            );
        }
    }
}
