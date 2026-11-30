//! Numeric samples for scripts/noise-gallery.py. All synthesis uses the public process API.
#[path = "field_gallery/dynamics.rs"]
mod dynamics;
use atlas_chance::chance::*;
use atlas_map::Bounds;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn grid(n: usize, mut f: impl FnMut([f64; 2]) -> f64) -> Vec<f64> {
    (0..n * n)
        .map(|i| f([(i % n) as f64, (i / n) as f64]))
        .collect()
}
fn atlas() -> Result<Value> {
    const N: usize = 112;
    let width = N as f64;
    let seed = Chance::named(42, "field gallery");
    let g = Gradient::new(seed, 23.)?;
    let cells = Cellular::new(seed, 15.)?;
    let fbm = Fractal::new(seed, 54., 7, 2., 0.48, FractalShape::Fbm)?;
    let ridges = Fractal::new(seed, 54., 7, 2., 0.48, FractalShape::Ridges)?;
    let bounds = Bounds(0., 0., width, width);
    let rock = Gabor::window(seed, bounds, 9., 0.018, |p| GaborControl {
        bearing: 0.9 * (p[0] / 35.).sin(),
        amplitude: 1.,
        wavelength: 7. + 4. * (0.5 + 0.5 * (p[1] / 40.).cos()),
    })?;
    let rate = |[x, y]: [f64; 2]| {
        0.002 + 0.045 * (-((y - 53. - 23. * (x / 25.).sin()) / 17.).powi(2)).exp()
    };
    Ok(json!({
        "gradient":grid(N,|p|g.sample(p).value),
        "fbm":grid(N,|p|fbm.sample(p,1.)),
        "ridges":grid(N,|p|ridges.sample(p,1.)),
        "cells":grid(N,|p|{let v=cells.sample(p);v.second-v.nearest}),
        "oriented":grid(N,|p|rock.sample(p).unwrap()),
        "intensity":grid(N,rate),"events":seed.poisson_points(0,bounds,0.047,rate)?
    }))
}

#[derive(Deserialize)]
struct Inputs {
    width: usize,
    reference: Vec<f64>,
    exemplar: Vec<f64>,
}

fn conditioned(input: Inputs) -> Result<Value> {
    let n = input.width;
    if n < 10
        || n.checked_mul(n) != Some(input.reference.len())
        || input.exemplar.len() != input.reference.len()
    {
        return Err("Supply two matching square rasters at least ten pixels across".into());
    }
    let mut pins = vec![];
    let mut locations = vec![];
    for y in (2..n).step_by(7) {
        for x in (2..n).step_by(7) {
            let p = [x as f64, y as f64];
            locations.push(p);
            pins.push(Observation {
                point: p,
                value: input.reference[y * n + x],
                deviation: 0.,
            });
        }
    }
    let known: Vec<_> = input
        .reference
        .iter()
        .enumerate()
        .map(|(i, z)| {
            let x = i % n;
            (x < n / 3 || x >= 2 * n / 3).then_some(*z)
        })
        .collect();
    let basis = Chance::named(713, "terrain spectrum");
    let spectrum = GaussianSpectrum::new(basis, [6., 4.], 0.45, 128)?;
    let model = PatchPyramid::from_exemplar(&input.exemplar, n, 5, 4, 3)?;
    let single = PatchPrior::from_exemplar(&input.exemplar, n, 5, 4)?;
    let levels = [1.1, 0.65, 0.36, 0.2, 0.1, 0.05];
    let mut point_draws = vec![];
    let mut patch_draws = vec![];
    for roll in [42, 713] {
        let stream = Chance::named(roll, "terrain realization");
        let f = spectrum.draw(stream, &pins)?;
        point_draws.push(grid(n, |p| f.sample(p)));
        patch_draws.push(model.inpaint(stream, n, &known, &levels, 12)?);
    }
    let single = single.inpaint(
        Chance::named(42, "terrain realization"),
        n,
        &known,
        &levels,
        12,
    )?;
    Ok(
        json!({"pins":locations,"known":known,"point_draws":point_draws,"patch_draws":patch_draws,"single":single}),
    )
}
fn main() -> Result<()> {
    let inputs = serde_json::from_reader(io::stdin().lock())?;
    let now = std::time::Instant::now();
    let out = json!({"fields":atlas()?,"conditioned":conditioned(inputs)?,"dynamics":dynamics::panels()?});
    eprintln!(
        "Field and conditioning samples computed in {:.3} s",
        now.elapsed().as_secs_f64()
    );
    serde_json::to_writer(io::stdout().lock(), &out)?;
    Ok(())
}
