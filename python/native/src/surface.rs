//! Scalar grid adapters.
use crate::{
    science::{dimensions, records, samples},
    vector,
};
use atlas_hpc::surface::{apply, prominence, Op, Patch};
use pyo3::{buffer::PyBuffer, exceptions::PyValueError, prelude::*, types::PyBytes};

type Edit = ([usize; 2], usize, String, PyBuffer<f64>, PyBuffer<f64>);

#[pyfunction]
fn apply_patches<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    grid: PyBuffer<f64>,
    edits: Vec<Edit>,
) -> PyResult<Bound<'py, PyBytes>> {
    let mut z = vector(py, grid)?;
    dimensions(shape, z.len())?;
    let mut patches = Vec::with_capacity(edits.len());
    for (origin, cols, operation, values, weights) in edits {
        let op = match operation.as_str() {
            "add" => Op::Add,
            "blend" => Op::Blend,
            "raise" => Op::Raise,
            "lower" => Op::Lower,
            _ => return Err(PyValueError::new_err("Unknown grid operation")),
        };
        patches.push(Patch {
            origin,
            cols,
            op,
            values: vector(py, values)?,
            weights: vector(py, weights)?,
        });
    }
    py.detach(|| apply(&mut z, shape[1], &patches))
        .map_err(PyValueError::new_err)?;
    samples(py, &z)
}
#[pyfunction]
fn grid_prominence<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    grid: PyBuffer<f64>,
    wraps: bool,
) -> PyResult<Bound<'py, PyBytes>> {
    let z = vector(py, grid)?;
    dimensions(shape, z.len())?;
    let peaks = py.detach(|| prominence(&z, shape[1], wraps));
    samples(py, peaks.as_flattened())
}
#[pyfunction]
fn transport<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    cells: PyBuffer<f64>,
    interfaces: Option<PyBuffer<f64>>,
    launches: PyBuffer<f64>,
    periodic: bool,
    tolerance: f64,
) -> PyResult<Bound<'py, PyBytes>> {
    let cells = vector(py, cells)?;
    let lines = interfaces
        .map(|v| vector(py, v))
        .transpose()?
        .unwrap_or_default();
    let rays = vector(py, launches)?;
    let (grid, edges, starts) = (records(&cells)?, records(&lines)?, records(&rays)?);
    let result = py
        .detach(|| atlas_hpc::transport::transport(shape, grid, edges, starts, periodic, tolerance))
        .map_err(PyValueError::new_err)?;
    samples(py, result.as_flattened())
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(transport, m)?)?;
    m.add_function(wrap_pyfunction!(apply_patches, m)?)?;
    m.add_function(wrap_pyfunction!(grid_prominence, m)?)?;
    Ok(())
}
