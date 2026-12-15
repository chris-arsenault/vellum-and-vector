//! Traverse native detail cells without expanding a sparse quadtree to its finest spacing.
use super::{DetailMap, Point, INTERNAL_BIT};

#[derive(Clone, Copy, Default)]
pub(crate) struct Leaf {
    x: i32,
    y: i32,
    span: i32,
}

// Each split keeps the southwest child's index and contributes three new indices.
fn child(parent: usize, first_new: usize, quadrant: usize) -> usize {
    if quadrant == 0 {
        parent
    } else {
        first_new + quadrant - 1
    }
}

impl DetailMap {
    pub(crate) fn leaves_into(&self, leaves: &mut Vec<Leaf>) -> Result<(), String> {
        let span = i32::from(self.multiplier());
        if self.rows.max(self.cols) > (i32::MAX / span) as usize {
            return Err("Detail coordinates exceed addressable range".into());
        }
        leaves.resize(self.leaf_count(), Leaf::default());
        for (index, &entry) in self.roots.iter().enumerate() {
            let x = (index % self.cols) as i32 * span;
            let y = (index / self.cols) as i32 * span;
            self.fill_leaf(leaves, index, entry, Leaf { x, y, span });
        }
        Ok(())
    }

    fn fill_leaf(&self, leaves: &mut [Leaf], id: usize, entry: u32, cell: Leaf) {
        if entry & INTERNAL_BIT == 0 {
            leaves[id] = cell;
            return;
        }
        let node = (entry & !INTERNAL_BIT) as usize;
        let span = cell.span / 2;
        for (q, &next) in self.nodes[node].children.iter().enumerate() {
            let x = cell.x + (q % 2) as i32 * span;
            let y = cell.y + (q / 2) as i32 * span;
            self.fill_leaf(
                leaves,
                child(id, self.roots.len() + 3 * node, q),
                next,
                Leaf { x, y, span },
            );
        }
    }

    pub(crate) fn center(&self, cell: Leaf) -> Point {
        let scale = f64::from(self.multiplier());
        let half = 0.5 * f64::from(cell.span);
        let u = (f64::from(cell.x) + half) / (self.cols as f64 * scale);
        let v = (f64::from(cell.y) + half) / (self.rows as f64 * scale);
        crate::spatial::at(self.frame, u, v)
    }

    fn leaf_at(&self, x: i32, y: i32, wraps: bool) -> Option<usize> {
        let mut span = i32::from(self.multiplier());
        let width = self.cols as i32 * span;
        let x = if wraps { x.rem_euclid(width) } else { x };
        if x < 0 || y < 0 || x >= width || y >= self.rows as i32 * span {
            return None;
        }
        let mut id = (y / span) as usize * self.cols + (x / span) as usize;
        let mut entry = self.roots[id];
        while entry & INTERNAL_BIT != 0 {
            let node = (entry & !INTERNAL_BIT) as usize;
            span /= 2;
            let q = usize::from(x & span != 0) + 2 * usize::from(y & span != 0);
            id = child(id, self.roots.len() + 3 * node, q);
            entry = self.nodes[node].children[q];
        }
        Some(id)
    }

    /// Include corner contacts and every finer neighbour along a shared edge.
    pub(crate) fn adjacent(
        &self,
        leaves: &[Leaf],
        id: usize,
        wraps: bool,
        mut visit: impl FnMut(usize),
    ) {
        let Leaf { x, y, span } = leaves[id];
        for row in [y - 1, y + span] {
            let mut col = x - 1;
            while col <= x + span {
                if let Some(i) = self.leaf_at(col, row, wraps) {
                    visit(i);
                    let step = leaves[i].span;
                    col += step - col.rem_euclid(step);
                } else {
                    col += 1;
                }
            }
        }
        for col in [x - 1, x + span] {
            let mut row = y;
            while row < y + span {
                let Some(i) = self.leaf_at(col, row, wraps) else {
                    break;
                };
                visit(i);
                row = leaves[i].y + leaves[i].span;
            }
        }
    }
}
