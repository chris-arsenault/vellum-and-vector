//! Packed, native-endian f64 in row-major order. Borrowed buffers never cross detach.
mod authoring;
mod raster;
mod regions;
mod vector;
use atlas_chance::chance::Chance;
use atlas_hpc::PrefixProfile;
use pyo3::{buffer::PyBuffer, exceptions::PyValueError, prelude::*, types::PyBytes};

fn vector(py: Python<'_>, data: PyBuffer<f64>) -> PyResult<Vec<f64>> {
    if data.dimensions() != 1 || !data.is_c_contiguous() {
        return Err(PyValueError::new_err("Expected a contiguous vector"));
    }
    let values = data.to_vec(py)?;
    if values.is_empty() || values.iter().any(|x| !x.is_finite()) {
        return Err(PyValueError::new_err("Expected finite samples"));
    }
    Ok(values)
}

#[pyfunction]
fn noise_grid<'py>(
    py: Python<'py>,
    seed: i32,
    purpose: &str,
    scale: f64,
    octaves: u16,
    x: PyBuffer<f64>,
    y: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    if purpose.is_empty() || !(scale.is_finite() && scale > 0.) || octaves == 0 {
        return Err(PyValueError::new_err("Invalid field parameters"));
    }
    let x = vector(py, x)?;
    let y = vector(py, y)?;
    let noise = Chance::named(seed, purpose).noise(scale, usize::from(octaves));
    let mut values = Vec::new();
    let size = x
        .len()
        .checked_mul(y.len())
        .ok_or_else(|| PyValueError::new_err("Grid overflow"))?;
    values
        .try_reserve_exact(size)
        .map_err(|_| pyo3::exceptions::PyMemoryError::new_err("Grid allocation failed"))?;
    py.detach(|| {
        for row in y {
            for &col in &x {
                values.push(noise.signed([col, row]));
            }
        }
    });
    if values.iter().any(|v| !v.is_finite()) {
        return Err(PyValueError::new_err(
            "Field resolution exceeds floating point range",
        ));
    }
    Ok(PyBytes::new(py, bytemuck::cast_slice(&values)))
}

#[pyfunction]
fn profile_drops<'py>(
    py: Python<'py>,
    distances: PyBuffer<f64>,
    heights: PyBuffer<f64>,
    windows: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let distances = vector(py, distances)?;
    let heights = vector(py, heights)?;
    let windows = vector(py, windows)?;
    if distances.len() != heights.len()
        || distances[0] < 0.
        || distances.windows(2).any(|pair| pair[1] < pair[0])
    {
        return Err(PyValueError::new_err(
            "Expected ordered station distances and matching heights",
        ));
    }
    if !windows.len().is_multiple_of(2) || windows.chunks_exact(2).any(|w| w[1] < w[0]) {
        return Err(PyValueError::new_err("Expected start/end pairs"));
    }
    let values = py.detach(|| {
        let mut profile = PrefixProfile::with_capacity(distances.len());
        profile.rebuild(&distances, &heights);
        windows
            .chunks_exact(2)
            .map(|w| profile.positive_drop(w[0], w[1]))
            .collect::<Vec<_>>()
    });
    Ok(PyBytes::new(py, bytemuck::cast_slice(&values)))
}

#[pyfunction]
fn structure_vocabulary() -> &'static str {
    atlas_map::structure::VOCABULARY
}

#[pymodule]
fn atlas_native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("EditRejected", m.py().get_type::<vector::EditRejected>())?;
    m.add_function(wrap_pyfunction!(noise_grid, m)?)?;
    m.add_function(wrap_pyfunction!(profile_drops, m)?)?;
    m.add_function(wrap_pyfunction!(raster::raster_samples, m)?)?;
    m.add_function(wrap_pyfunction!(raster::terrain_raster, m)?)?;
    m.add_function(wrap_pyfunction!(authoring::authoring_catalog, m)?)?;
    m.add_function(wrap_pyfunction!(authoring::paint_terrain, m)?)?;
    m.add_function(wrap_pyfunction!(authoring::restore_terrain, m)?)?;
    m.add_function(wrap_pyfunction!(vector::floor_shell, m)?)?;
    m.add_function(wrap_pyfunction!(vector::plan_edit, m)?)?;
    m.add_function(wrap_pyfunction!(vector::mark_edit, m)?)?;
    m.add_function(wrap_pyfunction!(structure_vocabulary, m)?)?;
    m.add_function(wrap_pyfunction!(regions::check_regions, m)?)?;
    m.add_function(wrap_pyfunction!(regions::put_region, m)?)?;
    m.add_function(wrap_pyfunction!(regions::region_choices, m)?)?;
    m.add_function(wrap_pyfunction!(regions::draw_region, m)?)?;
    Ok(())
}
