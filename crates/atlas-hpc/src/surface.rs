//! Ordered local edits and connected maxima on a row-major scalar field.
use crate::{ComponentRoots, RadixScratch};

pub enum Op {
    Add,
    Blend,
    Raise,
    Lower,
}
pub struct Patch {
    pub origin: [usize; 2],
    pub cols: usize,
    pub op: Op,
    pub values: Vec<f64>,
    pub weights: Vec<f64>,
}

/// Apply only the affected rectangles, in caller order.
pub fn apply(grid: &mut [f64], cols: usize, patches: &[Patch]) -> Result<(), &'static str> {
    if cols == 0 || !grid.len().is_multiple_of(cols) {
        return Err("Invalid destination grid");
    }
    for p in patches {
        let [row, col] = p.origin;
        if p.cols == 0
            || !p.values.len().is_multiple_of(p.cols)
            || col.saturating_add(p.cols) > cols
            || row.saturating_add(p.values.len() / p.cols) > grid.len() / cols
            || p.weights.len() != p.values.len()
        {
            return Err("Patch outside destination grid");
        }
        for (j, (values, weights)) in p
            .values
            .chunks_exact(p.cols)
            .zip(p.weights.chunks_exact(p.cols))
            .enumerate()
        {
            let start = (row + j) * cols + col;
            for ((z, &v), &w) in grid[start..start + p.cols]
                .iter_mut()
                .zip(values)
                .zip(weights)
            {
                let delta = match p.op {
                    Op::Add => v,
                    Op::Blend => v - *z,
                    Op::Raise => (v - *z).max(0.),
                    Op::Lower => (v - *z).min(0.),
                };
                *z += w * delta;
            }
        }
    }
    Ok(())
}

/// Descending component sweep from the V2 summit workspace, on a regular grid.
/// Return the cell and drop to its key saddle (or datum for a component root).
pub fn prominence(heights: &[f64], cols: usize, wraps: bool) -> Vec<[f64; 2]> {
    assert!(cols > 0 && heights.len().is_multiple_of(cols));
    let mut order: Vec<_> = (0..heights.len()).filter(|&i| heights[i] > 0.).collect();
    let mut radix = RadixScratch::default();
    radix.sort_indices_u32(&mut order, |i| !heights[i].to_bits() as u32);
    radix.sort_indices_u32(&mut order, |i| (!heights[i].to_bits() >> 32) as u32);
    let mut roots = ComponentRoots::default();
    roots.reset(heights.len());
    let mut peaks = Vec::new();
    for &cell in &order {
        roots.make(cell);
        let x = cell % cols;
        let neighbours = [
            cell.checked_sub(cols),
            (cell + cols < heights.len()).then_some(cell + cols),
            if x > 0 {
                Some(cell - 1)
            } else {
                wraps.then_some(cell + cols - 1)
            },
            if x + 1 < cols {
                Some(cell + 1)
            } else {
                wraps.then_some(cell - x)
            },
        ];
        for neighbour in neighbours.into_iter().flatten() {
            if !roots.active(neighbour) {
                continue;
            }
            let (a, b) = (roots.find(cell), roots.find(neighbour));
            if a == b {
                continue;
            }
            let (high, low) = if heights[a] > heights[b] || (heights[a] == heights[b] && a < b) {
                (a, b)
            } else {
                (b, a)
            };
            let drop = heights[low] - heights[cell];
            if drop > 0. {
                peaks.push((low, drop));
            }
            roots.link_roots(high, low);
        }
    }
    peaks.extend(
        order
            .iter()
            .copied()
            .filter(|&i| roots.is_root(i))
            .map(|i| (i, heights[i])),
    );
    // hpc-exempt: order only the surviving summits by height and cell identity.
    peaks.sort_unstable_by_key(|&(i, _)| (!heights[i].to_bits(), i));
    peaks.into_iter().map(|(i, p)| [i as f64, p]).collect()
}
