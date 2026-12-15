//! Fixed public API examples for the lab dynamics comparison.
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use atlas_chance::chance::*;
use serde_json::{json, Value};

const N: usize = 180;

fn grid(f: impl FnMut([f64; 2]) -> f64) -> Vec<f64> {
    (0..N * N)
        .map(|i| [(i % N) as f64, (i / N) as f64])
        .map(f)
        .collect()
}
fn coordinate([x, y]: [f64; 2]) -> [f64; 2] {
    [x, y].map(|v| 3.1 * ((v + 0.5) / N as f64 - 0.5))
}
fn dataset(f: impl FnMut([f64; 2]) -> f64) -> Result<Field<'static>> {
    Ok(Field::raster(
        grid(f),
        [N, N],
        [0.; 2],
        [1.; 2],
        [Edge::Clamp; 2],
    )?)
}
fn cubic(inputs: &FieldInputs<'_>, mask: [f64; 3]) -> Result<Vec<f64>> {
    let c = [
        Field::weighted(-0.32, [(mask[0] * 0.36, inputs.get("temperature")?)]),
        Field::weighted(0.48, [(mask[1] * 0.40, inputs.get("moisture")?)]),
    ];
    let linear = Field::weighted(-0.25, [(mask[2] * 0.78, inputs.get("slope")?)]);
    let f = PolynomialFractal::new(
        OrbitPlane::Julia,
        vec![c, [linear, 0.0.into()], [0.0.into(), 0.0.into()]],
        64,
    )?;
    let mut orbit = f.sampler();
    Ok(grid(|p| {
        orbit(p, coordinate(p)).unwrap().unwrap_or(65) as f64
    }))
}
fn panels() -> Result<Value> {
    let seed = Chance::named(42, "conditional gallery");
    let height = dataset(|[x, y]| 24. * ((x + 0.35 * y) / 24.).sin())?;
    let inputs = FieldInputs::new([
        ("temperature", dataset(|[_, y]| (y - 90.) / 90.)?),
        ("moisture", dataset(|[x, y]| ((0.7 * x - y) / 39.).cos())?),
        ("slope", height.derivative(0, 1.)?),
    ])?;
    let masks = [
        [0., 0., 0.],
        [1., 1., 1.],
        [0., 1., 1.],
        [1., 0., 1.],
        [1., 1., 0.],
    ];
    let cubics = masks
        .into_iter()
        .map(|m| cubic(&inputs, m))
        .collect::<Result<Vec<_>>>()?;
    let mean = Field::weighted(1., [(0.45, inputs.get("moisture")?)]);
    let roughness = Field::weighted(
        0.32,
        [
            (0.18, inputs.get("temperature")?),
            (0.1, inputs.get("slope")?),
        ],
    );
    let cascade = LognormalCascade::field(seed, [0.; 2], 64., mean, vec![roughness; 7])?;
    let mandelbrot = PolynomialFractal::mandelbrot(80)?;
    let mut orbit = mandelbrot.sampler();
    let mandelbrot = grid(|p| {
        let [x, y] = coordinate(p);
        orbit(p, [x - 0.55, y]).unwrap().unwrap_or(81) as f64
    });
    let branch = |matrix, x: f64, y: f64, weight: f64| AffineBranch {
        matrix,
        offset: [x.into(), y.into()],
        weight: weight.into(),
    };
    let fern = AffineSystem::new(vec![
        branch([[0., 0.], [0., 0.16]], 0., 0., 1.),
        branch([[0.85, 0.04], [-0.04, 0.85]], 0., 1.6, 85.),
        branch([[0.2, -0.26], [0.23, 0.22]], 0., 1.6, 7.),
        branch([[-0.15, 0.28], [0.26, 0.24]], 0., 0.44, 7.),
    ])?;
    let points: Vec<_> = fern
        .orbit([0.; 2], [0.; 2], seed.stream(0))?
        .skip(40)
        .take(11000)
        .collect();
    let harmonic = Lissajous {
        amplitudes: [1.0.into(), 1.0.into()],
        frequencies: [3.0.into(), 4.0.into()],
        phases: [0.4.into(), 0.0.into()],
    };
    let harmonic = harmonic.curve([0.; 2])?;
    let curve: Vec<_> = (0..=750).map(|i| harmonic(i as f64 / 750.)).collect();
    let spectra = [
        PowerSpectrum::WHITE,
        PowerSpectrum::PINK,
        PowerSpectrum::BROWN,
    ]
    .into_iter()
    .map(|s| s.tile(seed, [N, N], [1.; 2]))
    .collect::<std::result::Result<Vec<_>, _>>()?;
    let schedule = FreeNoise::new(seed, 48, 12, 4)?;
    let mut controls = Vec::new();
    for name in ["temperature", "moisture", "slope"] {
        let field = inputs.get(name)?;
        controls.push(grid(|p| field.sample(p)));
    }
    Ok(
        json!({"controls":controls,"cubics":cubics,"cascade":grid(|p|cascade.sample(p)),
            "mandelbrot":mandelbrot,"fern":points,"curve":curve,"spectra":spectra,"schedule":schedule.indices()}),
    )
}

fn main() -> Result<()> {
    serde_json::to_writer(std::io::stdout().lock(), &panels()?)?;
    Ok(())
}
