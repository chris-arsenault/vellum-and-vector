//! Atlas chance primitives and the V1 lattice adapter.
use crate::lattice::TriangularLattice;
pub use atlas_chance::chance::*;
impl SpreadMesh for TriangularLattice {
    fn cell_count(&self) -> usize {
        self.len()
    }
    fn slots(&self, _: usize) -> usize {
        3
    }
    fn edge(&self, cell: usize, slot: usize) -> Option<(usize, f64)> {
        self.neighbor(cell, slot)
            .map(|next| (next, self.physical_distance(cell, next)))
    }
}
#[cfg(all(test, not(target_arch = "wasm32")))]
mod examples;
#[cfg(test)]
mod spread_tests;
