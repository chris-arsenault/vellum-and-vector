//! Numerical samplers. Python supplies the fields and experiment design.
use crate::science::{samples, vector};
use atlas_chance::chance::*;
use pyo3::{buffer::PyBuffer, exceptions::PyValueError, prelude::*, types::PyBytes};

fn invalid(e: &str) -> PyErr {
    PyValueError::new_err(e.to_owned())
}

fn raster(data: Vec<f64>, shape: [usize; 2]) -> PyResult<Field<'static>> {
    Field::raster(data, shape, [0.; 2], [1.; 2], [Edge::Clamp; 2]).map_err(invalid)
}

fn position(i: usize, width: usize) -> [f64; 2] {
    [(i % width) as f64, (i / width) as f64]
}

/// Cubic Julia with spatially varying constant and linear terms, or the quadratic parameter plane.
#[pyfunction]
fn escape_grid<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    x: PyBuffer<f64>,
    y: PyBuffer<f64>,
    iterations: u32,
    coefficients: Vec<PyBuffer<f64>>,
) -> PyResult<Bound<'py, PyBytes>> {
    let [width, height] = shape;
    let x = vector(py, x)?;
    let y = vector(py, y)?;
    if width != x.len() || height != y.len() {
        return Err(invalid("Axis length mismatch"));
    }
    let channels = coefficients
        .into_iter()
        .map(|v| vector(py, v))
        .collect::<PyResult<Vec<_>>>()?;
    let result = py.detach(move || {
        let poly = if channels.is_empty() {
            PolynomialFractal::mandelbrot(iterations as usize)
        } else {
            let [a, b, c]: [Vec<f64>; 3] = channels
                .try_into()
                .map_err(|_| invalid("Expected three cubic coefficient fields"))?;
            PolynomialFractal::new(
                OrbitPlane::Julia,
                vec![
                    [raster(a, shape)?, raster(b, shape)?],
                    [raster(c, shape)?, 0.0.into()],
                    [0.0.into(), 0.0.into()],
                ],
                iterations as usize,
            )
        }
        .map_err(invalid)?;
        let mut sample = poly.sampler();
        let mut out = Vec::new();
        for row in y {
            for &col in &x {
                out.push(
                    sample(position(out.len(), width), [col, row])
                        .map_err(invalid)?
                        .unwrap_or(iterations as usize + 1) as f64,
                )
            }
        }
        Ok::<_, PyErr>(out)
    })?;
    samples(py, &result)
}

#[pyfunction]
fn cascade_grid<'py>(
    py: Python<'py>,
    seed: i32,
    stream: &str,
    shape: [usize; 2],
    scale: (f64, u8),
    fields: (PyBuffer<f64>, PyBuffer<f64>),
) -> PyResult<Bound<'py, PyBytes>> {
    let (span, levels) = scale;
    let (mean, roughness) = fields;
    let mean = vector(py, mean)?;
    let roughness = vector(py, roughness)?;
    let result = py.detach(move || {
        let n = mean.len();
        let field = LognormalCascade::field(
            Chance::named(seed, stream),
            [0.; 2],
            span,
            raster(mean, shape)?,
            vec![raster(roughness, shape)?; levels as usize],
        )
        .map_err(invalid)?;
        Ok::<_, PyErr>(
            (0..n)
                .map(|i| field.sample(position(i, shape[0])))
                .collect::<Vec<_>>(),
        )
    })?;
    samples(py, &result)
}

#[pyfunction]
fn noise_schedule(
    seed: i32,
    stream: &str,
    length: usize,
    window: usize,
    stride: usize,
) -> PyResult<Vec<usize>> {
    Ok(
        FreeNoise::new(Chance::named(seed, stream), length, window, stride)
            .map_err(invalid)?
            .indices()
            .to_vec(),
    )
}

type Branch = ([[f64; 2]; 2], [f64; 2], f64);
#[pyfunction]
fn affine_orbit<'py>(
    py: Python<'py>,
    seed: i32,
    stream: &str,
    branches: Vec<Branch>,
    skip: usize,
    count: usize,
) -> PyResult<Bound<'py, PyBytes>> {
    let points = py
        .detach(|| {
            let system = AffineSystem::new(
                branches
                    .into_iter()
                    .map(|(matrix, offset, weight)| AffineBranch {
                        matrix,
                        offset: offset.map(Field::from),
                        weight: weight.into(),
                    })
                    .collect(),
            )?;
            let orbit = system.orbit([0.; 2], [0.; 2], Chance::named(seed, stream).stream(0))?;
            Ok::<_, &str>(orbit.skip(skip).take(count).flatten().collect::<Vec<_>>())
        })
        .map_err(invalid)?;
    samples(py, &points)
}

#[pyfunction]
fn harmonic_curve<'py>(
    py: Python<'py>,
    frequencies: [f64; 2],
    phases: [f64; 2],
    times: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let times = vector(py, times)?;
    let points = py
        .detach(|| {
            let harmonic = Lissajous {
                amplitudes: [1.0.into(), 1.0.into()],
                frequencies: frequencies.map(Field::from),
                phases: phases.map(Field::from),
            };
            let curve = harmonic.curve([0.; 2])?;
            Ok::<_, &str>(times.into_iter().flat_map(curve).collect::<Vec<_>>())
        })
        .map_err(invalid)?;
    samples(py, &points)
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(escape_grid, m)?)?;
    m.add_function(wrap_pyfunction!(cascade_grid, m)?)?;
    m.add_function(wrap_pyfunction!(noise_schedule, m)?)?;
    m.add_function(wrap_pyfunction!(affine_orbit, m)?)?;
    m.add_function(wrap_pyfunction!(harmonic_curve, m)?)?;
    Ok(())
}
