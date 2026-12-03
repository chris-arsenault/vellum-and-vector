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
use serde::{Deserialize, Serialize};
use std::rc::Rc;

/// What ice or water laid down on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Deposit {
    None,
    /// River-laid silt and sand of floodplains and plains.
    Alluvium,
    /// Coarse gravel of fans at mountain fronts.
    Fan,
    /// Fine lake and playa clay of filled basins.
    LakeBed,
    /// Ice-laid till of moraines and till plains.
    Till,
    /// Meltwater gravel spread beyond an ice margin.
    Outwash,
}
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
pub struct StationGrid {
    pub bounds: Bounds,
    pub cols: usize,
    pub rows: usize,
    /// Width of a world whose longitude wraps, when the grid covers it all.
    pub wrap: Option<f64>,
}
impl StationGrid {
    pub fn len(&self) -> usize {
        self.cols * self.rows
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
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
/// Fields over the drainage stations of a map: one value per station centre.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reshaping {
    #[serde(flatten)]
    pub grid: StationGrid,
    pub seed: u64,
    /// Metres the surface moved: below zero where worn down, above where built up.
    pub moved: Vec<f32>,
    /// Metres of material laid down, and what it is.
    pub laid: Vec<f32>,
    pub deposit: Vec<Deposit>,
    /// Metres of relief the work left below station spacing, and its kind.
    pub relief: Vec<f32>,
    pub texture: Vec<Texture>,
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
            deposit: vec![Deposit::None; n],
            relief: vec![0.; n],
            texture: vec![Texture::None; n],
            protected: vec![],
            footprint: None,
        }
    }
    /// What was laid down at `p`, and how thick, where anything was.
    pub fn deposit_at(&self, p: Point) -> Option<(Deposit, f64)> {
        let c = self.grid.around(p)?;
        let (i, _) = *c.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let thickness = self.grid.blend(&self.laid, p);
        (self.deposit[i] != Deposit::None && thickness > 0.1)
            .then_some((self.deposit[i], thickness))
    }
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
                6,
                2.,
                0.75,
                FractalShape::Ridges,
            )?,
            pits: Fractal::new(
                draw.nth(2),
                station * 0.25,
                4,
                2.,
                0.6,
                FractalShape::Turbulence,
            )?,
            knobs: Fractal::new(draw.nth(3), station * 0.35, 5, 2., 0.7, FractalShape::Fbm)?,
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
        let Some(c) = f.grid.around(p) else { return 0. };
        let moved: f64 = c.iter().map(|&(i, w)| f64::from(f.moved[i]) * w).sum();
        let mut relief = 0.;
        for &(i, w) in &c {
            let amount = f64::from(f.relief[i]) * w;
            if amount == 0. {
                continue;
            }
            relief += amount
                * match f.texture[i] {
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
        let k = atlas_gis::geometry::NativeGeos::new(0.01).unwrap();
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
