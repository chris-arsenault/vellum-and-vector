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
pub use atlas_materials::Deposit;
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
        let col = |x: f64| {
            let x = x as isize;
            if self.wrap.is_some() {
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
    /// Bake an immediate parent's reshaping into a child's single flat reshaping grid so
    /// queries stay O(1) at any zoom depth. When `include_parent_height` is true (regional
    /// zooms whose interior elevation is rebuilt from geology), parent carving and deposition
    /// are preserved via signed envelope dominance (avoiding both loss and double-carving).
    /// When false (City/Ground maps whose parent elevation is already baked into `BakedParent`),
    /// only new local height deltas are kept while parent deposits carry forward for Soils.
    pub fn compose_over(parent: &Self, mut local: Self, include_parent_height: bool) -> Self {
        let [sx, sy] = local.grid.step();
        let cols = local.grid.cols;
        let rows = local.grid.rows;
        for row in 0..rows {
            let y = local.grid.bounds.1 + (row as f64 + 0.5) * sy;
            for col in 0..cols {
                let x = local.grid.bounds.0 + (col as f64 + 0.5) * sx;
                let p = [x, y];
                let i = row * cols + col;
                if include_parent_height {
                    let pm = parent.moved_at(p);
                    let lm = f64::from(local.moved[i]);
                    let down = pm.min(0.).min(lm.min(0.));
                    let up = pm.max(0.).max(lm.max(0.));
                    local.moved[i] = (down + up) as f32;
                    if local.texture[i] == Texture::None || local.relief[i] <= 0.1 {
                        let (pr, pt) = parent.relief_at(p);
                        if pt != Texture::None && pr > 0.1 {
                            local.relief[i] = pr as f32;
                            local.texture[i] = pt;
                        }
                    }
                }
                if let Some((pdep, plaid)) = parent.deposit_at(p) {
                    if local.deposit[i].is_none() || plaid > f64::from(local.laid[i]) {
                        local.deposit[i] = Some(pdep);
                        local.laid[i] = plaid as f32;
                    }
                }
            }
        }
        local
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
}
