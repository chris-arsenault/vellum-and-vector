//! Summit prominence on the terrain evaluator's native detail cells. As the contour descends,
//! joining a higher summit's component establishes the lower summit's key saddle.
use crate::{
    detail::{leaves::Leaf, DetailMap},
    landforms::Form,
    spatial::{contains, Point},
};
use atlas_hpc::{ComponentRoots, RadixScratch};

#[derive(Default)]
pub struct Summits {
    peaks: Vec<(Point, f64, f64)>,
}
/// Retained by the execution host across publications, independent of saved revisions.
#[derive(Default)]
pub struct SummitWorkspace {
    leaves: Vec<Leaf>,
    heights: Vec<f64>,
    order: Vec<usize>,
    radix: RadixScratch,
    roots: ComponentRoots,
    peaks_by_cell: Vec<(usize, f64)>,
    result: Summits,
}
impl SummitWorkspace {
    pub fn measure(
        &mut self,
        detail: &DetailMap,
        wraps: bool,
        height: impl Fn(Point) -> Result<f64, String>,
    ) -> Result<&Summits, String> {
        detail.leaves_into(&mut self.leaves)?;
        atlas_hpc::try_collect_into(
            &mut self.heights,
            self.leaves.iter().map(|&leaf| height(detail.center(leaf))),
        )?;
        let heights = &self.heights;
        self.order.clear();
        self.order
            .extend((0..heights.len()).filter(|&i| heights[i] > 0.));
        // Stable low then high word passes preserve the full precision of positive heights.
        self.radix
            .sort_indices_u32(&mut self.order, |i| !heights[i].to_bits() as u32);
        self.radix
            .sort_indices_u32(&mut self.order, |i| (!heights[i].to_bits() >> 32) as u32);
        let roots = &mut self.roots;
        roots.reset(heights.len());
        self.peaks_by_cell.clear();
        for &cell in &self.order {
            roots.make(cell);
            detail.adjacent(&self.leaves, cell, wraps, |neighbour| {
                if !roots.active(neighbour) {
                    return;
                }
                let (a, b) = (roots.find(cell), roots.find(neighbour));
                if a == b {
                    return;
                }
                let (high, low) = if heights[a] > heights[b] || (heights[a] == heights[b] && a < b)
                {
                    (a, b)
                } else {
                    (b, a)
                };
                let prominence = heights[low] - heights[cell];
                if prominence > 0. {
                    self.peaks_by_cell.push((low, prominence));
                }
                roots.link_roots(high, low);
            });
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
        self.result.peaks.extend(
            self.peaks_by_cell
                .iter()
                .map(|&(i, prominence)| (detail.center(self.leaves[i]), heights[i], prominence)),
        );
        Ok(&self.result)
    }
}
impl Summits {
    pub fn peaks(&self) -> &[(Point, f64, f64)] {
        &self.peaks
    }
    pub fn of(&self, form: &Form) -> Option<(Point, f64, f64)> {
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
    use atlas_map::Bounds;

    #[test]
    fn saddle_preserves_relief_smaller_than_a_float32_height_step() {
        let detail = DetailMap::uniform(Bounds(0., 0., 5., 1.), 1.);
        let mut work = SummitWorkspace::default();
        let peaks = work
            .measure(&detail, false, |[x, _]| {
                Ok([0., 1100.00003, 1100., 1400., 0.][x as usize])
            })
            .unwrap()
            .peaks();
        assert!(peaks
            .iter()
            .any(|&(p, _, relief)| p[0] == 1.5 && relief > 0.00002 && relief < 0.00004));
    }

    #[test]
    fn a_reused_sweep_keeps_the_first_tied_peak_and_drops_underwater_cells() {
        let detail = DetailMap::uniform(Bounds(0., 0., 5., 1.), 1.);
        let mut w = SummitWorkspace::default();
        let first = w
            .measure(&detail, false, |[x, _]| {
                Ok([10., 10., 3., 10., 0.][x as usize])
            })
            .unwrap();
        assert_eq!(
            first.peaks(),
            &[([0.5, 0.5], 10., 10.), ([3.5, 0.5], 10., 7.)]
        );
        assert!(w
            .measure(&detail, false, |_| Ok(-1.))
            .unwrap()
            .peaks()
            .is_empty());
        let island = |[x, _]: Point| Ok([10., 0., 0., 0., 12.][x as usize]);
        assert_eq!(w.measure(&detail, false, island).unwrap().peaks().len(), 2);
        assert_eq!(w.measure(&detail, true, island).unwrap().peaks().len(), 1);
    }

    #[test]
    fn narrow_peak_and_saddle_survive_the_transition_to_coarse_ground() {
        use crate::{detail::DetailTrigger, scale::WorldFrame};
        let frame = Bounds(0., 0., 20., 1.);
        let detail = DetailMap::build(
            WorldFrame {
                bounds: frame,
                geography: None,
            },
            frame,
            1.,
            8,
            vec![DetailTrigger::disc([3., 0.5], 0.2)],
        );
        let mut w = SummitWorkspace::default();
        let peaks = w
            .measure(&detail, false, |[x, _]| {
                Ok(if (x - 3.).abs() < 0.1 {
                    110.
                } else if x > 18. {
                    140.
                } else {
                    80.
                })
            })
            .unwrap()
            .peaks();
        assert_eq!(peaks.len(), 2);
        assert!(peaks
            .iter()
            .any(|&(p, _, relief)| (p[0] - 3.).abs() < 0.1 && (relief - 30.).abs() < 0.01));
    }
}
