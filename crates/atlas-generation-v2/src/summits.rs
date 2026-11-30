//! Summit prominence on the realized, sampled land surface. As the contour descends,
//! joining a higher summit's component establishes the lower summit's key saddle.
use crate::{
    landforms::Form,
    spatial::{at, contains, Point},
};
use atlas_hpc::{ComponentRoots, RadixScratch};
use atlas_publication::raster::RasterGrid;
use std::io;
#[derive(Default)]
pub struct Summits {
    peaks: Vec<(Point, f32, f32)>,
}
/// Retained by the execution host across publications, independent of saved revisions.
#[derive(Default)]
pub struct SummitWorkspace {
    order: Vec<usize>,
    radix: RadixScratch,
    roots: ComponentRoots,
    peaks_by_cell: Vec<(usize, f32)>,
    result: Summits,
}
impl SummitWorkspace {
    pub fn measure(&mut self, grid: RasterGrid, heights: &[f32]) -> io::Result<&Summits> {
        if grid.count()? != heights.len() {
            return Err(io::Error::other(
                "Heights do not cover the measurement window",
            ));
        }
        let cols = grid.width as usize;
        let rows = grid.height as usize;
        self.order.clear();
        if self.order.capacity() < heights.len() {
            let land = heights.iter().filter(|&&height| height > 0.).count();
            self.order.reserve_exact(land);
        }
        self.order
            .extend((0..heights.len()).filter(|&i| heights[i] > 0.));
        // Positive IEEE floats are ordered by their unsigned bits. Invert for
        // descending height. Stable radix passes preserve ascending cell ID on ties.
        self.radix
            .sort_indices_u32(&mut self.order, |i| !heights[i].to_bits());
        let roots = &mut self.roots;
        roots.reset(heights.len());
        self.peaks_by_cell.clear();
        for &cell in &self.order {
            roots.make(cell);
            let (x, y) = (cell % cols, cell / cols);
            for j in y.saturating_sub(1)..=(y + 1).min(rows - 1) {
                for i in x.saturating_sub(1)..=(x + 1).min(cols - 1) {
                    let neighbour = j * cols + i;
                    if !roots.active(neighbour) {
                        continue;
                    }
                    let (a, b) = (roots.find(cell), roots.find(neighbour));
                    if a == b {
                        continue;
                    }
                    let (high, low) =
                        if heights[a] > heights[b] || (heights[a] == heights[b] && a < b) {
                            (a, b)
                        } else {
                            (b, a)
                        };
                    let prominence = heights[low] - heights[cell];
                    if prominence > 0. {
                        self.peaks_by_cell.push((low, prominence));
                    }
                    roots.link_roots(high, low);
                }
            }
        }
        self.peaks_by_cell.extend(
            self.order
                .iter()
                .copied()
                .filter(|&i| roots.is_root(i))
                .map(|i| (i, heights[i])),
        );
        // Merges discover summits in saddle order. Restore the output's descending
        // summit height and ascending cell ID, including isolated island peaks.
        self.peaks_by_cell
            .sort_unstable_by_key(|&(i, _)| (!heights[i].to_bits(), i));
        self.result.peaks.clear();
        self.result
            .peaks
            .extend(self.peaks_by_cell.iter().map(|&(i, prominence)| {
                (
                    at(
                        grid.bounds,
                        ((i % cols) as f64 + 0.5) / cols as f64,
                        1. - ((i / cols) as f64 + 0.5) / rows as f64,
                    ),
                    heights[i],
                    prominence,
                )
            }));
        Ok(&self.result)
    }
}
impl Summits {
    pub fn measure(grid: RasterGrid, heights: &[f32]) -> io::Result<Self> {
        let mut work = SummitWorkspace::default();
        work.measure(grid, heights)?;
        Ok(work.result)
    }
    pub fn peaks(&self) -> &[(Point, f32, f32)] {
        &self.peaks
    }
    pub fn of(&self, form: &Form) -> Option<(Point, f32, f32)> {
        let support = form.support();
        let ridges = form.ridges.index();
        self.peaks
            .iter()
            .filter(|(p, _, _)| {
                contains(support, *p) && form.contribution(*p, &ridges) > form.height * 0.05
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .copied()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summit_above_a_saddle_is_distinct_from_height_above_sea() {
        let g = RasterGrid {
            width: 5,
            height: 1,
            bounds: atlas_map::Bounds(0., 0., 5., 1.),
        };
        let measured = Summits::measure(g, &[0., 110., 80., 140., 0.]).unwrap();
        assert!(measured
            .peaks
            .iter()
            .any(|&(_, h, p)| h == 110. && p == 30.));
    }

    #[test]
    fn a_reused_sweep_keeps_the_first_tied_peak_and_drops_underwater_cells() {
        let g = RasterGrid {
            width: 5,
            height: 1,
            bounds: atlas_map::Bounds(0., 0., 5., 1.),
        };
        let mut w = SummitWorkspace::default();
        let first = w.measure(g, &[10., 10., 3., 10., 0.]).unwrap();
        assert_eq!(
            first.peaks(),
            &[([0.5, 0.5], 10., 10.), ([3.5, 0.5], 10., 7.)]
        );
        assert!(w
            .measure(g, &[0., -1., 0., f32::NAN, -0.])
            .unwrap()
            .peaks()
            .is_empty());
        assert_eq!(
            w.measure(g, &[0., 1., 0., 2., 2.]).unwrap().peaks().len(),
            2
        );
    }
}
