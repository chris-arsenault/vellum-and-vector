//! Direct Rust reference for tools/grid.py.
use atlas_chance::chance::Chance;
use std::{hint::black_box, time::Instant};
fn main() {
    let axis: Vec<_> = (0..512).map(f64::from).collect();
    let start = Instant::now();
    for _ in 0..20 {
        let field = Chance::named(45, "terrain").noise(56., 4);
        let mut samples = Vec::with_capacity(axis.len() * axis.len());
        for &y in &axis {
            for &x in &axis {
                samples.push(field.signed([x, y]));
            }
        }
        black_box(samples);
    }
    println!("Rust {:.2} ms/grid", start.elapsed().as_secs_f64() * 50.);
}
