//! Each call runs a complete grid operation with native iteration buffers.
use crate::{
    science::{dimensions, optional_vector, records, samples},
    vector,
};
use atlas_hpc::grid::{self as physical_grid, GridScratch};
use pyo3::{buffer::PyBuffer, exceptions::PyValueError, prelude::*, types::PyBytes};

type Pair<'py> = (Bound<'py, PyBytes>, Bound<'py, PyBytes>);

fn grid(py: Python<'_>, shape: [usize; 2], data: PyBuffer<f64>) -> PyResult<Vec<f64>> {
    let data = vector(py, data)?;
    dimensions(shape, data.len())?;
    Ok(data)
}

fn rates(values: &[f64]) -> PyResult<()> {
    if values.iter().any(|v| !v.is_finite() || *v < 0.) {
        return Err(PyValueError::new_err(
            "Expected non-negative finite controls",
        ));
    }
    Ok(())
}

#[pyfunction]
fn incise<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    heights: PyBuffer<f64>,
    hardness: PyBuffer<f64>,
    controls: [f64; 9],
    iters: u32,
) -> PyResult<Pair<'py>> {
    let mut h = grid(py, shape, heights)?;
    let rock = grid(py, shape, hardness)?;
    rates(&controls)?;
    let [kappa, diffusion, area_exponent, quantile, limit, resistance, diffusion_sigma, erosion_sigma, spread] =
        controls;
    if quantile > 1. || resistance > 1. || spread > 1. {
        return Err(PyValueError::new_err("Expected fractions in 0..1"));
    }
    let model = physical_grid::StreamPower {
        kappa,
        diffusion,
        area_exponent,
        quantile,
        limit,
        resistance,
        diffusion_sigma,
        erosion_sigma,
        spread,
    };
    let [rows, cols] = shape;
    let area = py.detach(|| {
        let mut scratch = GridScratch::default();
        physical_grid::evolve_stream_power(
            &mut h,
            &rock,
            shape,
            model,
            iters as usize,
            &mut scratch,
        );
        // The solver's last routing precedes the last incision.
        scratch.drainage(&h, rows, cols);
        scratch.area
    });
    Ok((samples(py, &h)?, samples(py, &area)?))
}

#[pyfunction]
fn gaussian<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    values: PyBuffer<f64>,
    sigma: f64,
) -> PyResult<Bound<'py, PyBytes>> {
    let source = grid(py, shape, values)?;
    rates(&[sigma])?;
    let mut filtered = vec![0.; source.len()];
    py.detach(|| {
        physical_grid::gaussian_blur_2d(
            &source,
            &mut filtered,
            &mut Vec::new(),
            shape[0],
            shape[1],
            sigma,
        );
    });
    samples(py, &filtered)
}

#[pyfunction]
fn drainage<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    heights: PyBuffer<f64>,
) -> PyResult<(
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
)> {
    let h = grid(py, shape, heights)?;
    let mut scratch = GridScratch::default();
    py.detach(|| scratch.drainage(&h, shape[0], shape[1]));
    Ok((
        samples(py, &scratch.area)?,
        samples(py, &scratch.slope)?,
        samples(py, scratch.filled_heights())?,
    ))
}

#[pyfunction]
fn talus<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    heights: PyBuffer<f64>,
    hardness: PyBuffer<f64>,
    controls: [f64; 3],
    iters: u32,
) -> PyResult<Bound<'py, PyBytes>> {
    let mut h = grid(py, shape, heights)?;
    let rock = grid(py, shape, hardness)?;
    rates(&controls)?;
    let [base, boost, rate] = controls;
    py.detach(|| {
        physical_grid::talus_relax(
            &mut h,
            &rock,
            shape[0],
            shape[1],
            base,
            boost,
            rate,
            iters as usize,
            &mut GridScratch::default(),
        )
    });
    samples(py, &h)
}

#[pyfunction]
fn ridge<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    bounds: [f64; 4],
    segments: PyBuffer<f64>,
    peaks: PyBuffer<f64>,
    normals: (PyBuffer<f64>, PyBuffer<f64>),
    controls: [f64; 5],
) -> PyResult<Pair<'py>> {
    let [w, s, e, n] = bounds;
    let [r, rp, decay, age, asymmetry] = controls;
    if !(w < e && s < n && (e - w).is_finite() && (n - s).is_finite())
        || !controls.iter().all(|v| v.is_finite())
        || r <= 0.
        || rp <= 0.
        || decay <= 0.
    {
        return Err(PyValueError::new_err(
            "Invalid ridge bounds, radii or controls",
        ));
    }
    let x = grid(py, shape, normals.0)?;
    let y = grid(py, shape, normals.1)?;
    let segments = optional_vector(py, segments)?;
    let peaks = optional_vector(py, peaks)?;
    let peaks = records::<3>(&peaks)?;
    let lines: Vec<_> = records::<6>(&segments)?
        .iter()
        .map(|&[a, b, c, d, p, q]| ([a, b], [c, d], p, q))
        .collect();
    let mut ridge = vec![0.; x.len()];
    let mut rock = vec![0.; x.len()];
    py.detach(|| {
        physical_grid::vector_ridge_hardness(
            (w, s, e, n),
            shape[0],
            shape[1],
            &lines,
            peaks,
            &x,
            &y,
            (r, rp, decay),
            (age, asymmetry),
            &mut ridge,
            &mut rock,
        )
    });
    Ok((samples(py, &ridge)?, samples(py, &rock)?))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(gaussian, m)?)?;
    m.add_function(wrap_pyfunction!(incise, m)?)?;
    m.add_function(wrap_pyfunction!(drainage, m)?)?;
    m.add_function(wrap_pyfunction!(talus, m)?)?;
    m.add_function(wrap_pyfunction!(ridge, m)?)?;
    Ok(())
}
