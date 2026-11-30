use crate::lattice::TriangularLattice;
pub use atlas_chance::noise::*;
impl NoiseSpace for TriangularLattice {
    fn periodic_width(&self) -> Option<f64> {
        self.periodic_width()
    }
    fn origin(&self) -> [f64; 2] {
        self.origin()
    }
}
