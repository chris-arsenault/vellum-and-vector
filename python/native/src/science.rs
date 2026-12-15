//! Bulk numerical operations for Python callers. Borrow Python memory only while attached.
use super::vector;
use atlas_chance::chance::{Chance, GaussianSpectrum, Observation};
use pyo3::{buffer::PyBuffer, exceptions::PyValueError, prelude::*, types::PyBytes};

fn samples<'py>(py: Python<'py>, values: &[f64]) -> PyResult<Bound<'py, PyBytes>> {
    if !values.iter().all(|v| v.is_finite()) {
        return Err(PyValueError::new_err("Non-finite numerical result"));
    }
    Ok(PyBytes::new(py, bytemuck::cast_slice(values)))
}

fn records<const N: usize>(data: &[f64]) -> PyResult<&[[f64; N]]> {
    let (rows, tail) = data.as_chunks();
    if !tail.is_empty() {
        return Err(PyValueError::new_err(format!(
            "Expected groups of {N} values"
        )));
    }
    Ok(rows)
}

#[pyfunction]
fn conditioned<'py>(
    py: Python<'py>,
    seed: i32,
    lengths: [f64; 2],
    bearing: f64,
    modes: u16,
    points: PyBuffer<f64>,
    pins: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let points = vector(py, points)?;
    let points = records::<2>(&points)?;
    let pins = if pins.item_count() == 0 && pins.dimensions() == 1 {
        Vec::new()
    } else {
        vector(py, pins)?
    };
    let observations: Vec<_> = records::<4>(&pins)?
        .iter()
        .map(|&[x, y, value, deviation]| Observation {
            point: [x, y],
            value,
            deviation,
        })
        .collect();
    let result = py
        .detach(|| -> Result<Vec<_>, &'static str> {
            let basis = GaussianSpectrum::new(
                Chance::named(seed, "relief.spectrum"),
                lengths,
                bearing,
                usize::from(modes),
            )?;
            let field = basis.draw(Chance::named(seed, "relief.realization"), &observations)?;
            Ok(points.iter().map(|&p| field.sample(p)).collect())
        })
        .map_err(PyValueError::new_err)?;
    samples(py, &result)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(conditioned, m)?)?;
    Ok(())
}
