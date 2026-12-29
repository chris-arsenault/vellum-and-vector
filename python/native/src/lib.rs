//! Packed, native-endian f64 in row-major order. Borrowed buffers never cross detach.
mod authoring;
mod catalogues;
mod contracts;
mod dynamics;
mod forms;
mod landforms;
mod measure;
mod overlays;
mod raster;
mod regions;
mod science;
mod streets;
mod surface;
// The comparison generator. Nothing else depends on it, and it is neither linted nor tested.
#[cfg(feature = "v2")]
#[rustfmt::skip]
mod v2;
mod vector;
use crate::science::vector;
use atlas_chance::chance::Chance;
use atlas_hpc::PrefixProfile;
use pyo3::{buffer::PyBuffer, exceptions::PyValueError, prelude::*, types::PyBytes};

/// Draw all owner streams for one candidate. A continental geology stream uses
/// the world seed directly. Later groups also include the captured area identity.
#[pyfunction]
fn process_seeds(seed: i32, area: &[u8], streams: Vec<(String, u32)>) -> PyResult<Vec<u32>> {
    if !matches!(area.len(), 0 | 16) || streams.iter().any(|(name, _)| name.is_empty()) {
        return Err(PyValueError::new_err(
            "Expected owner names and an optional area UUID",
        ));
    }
    Ok(streams
        .into_iter()
        .map(|(purpose, roll)| {
            let stream = Chance::named(seed, &purpose);
            let stream = if area.is_empty() {
                stream
            } else {
                stream.about(area)
            };
            stream.nth(roll as i32).seed() as u32
        })
        .collect())
}

#[pyfunction]
#[expect(
    clippy::too_many_arguments,
    reason = "The GIL token is implicit in the six-argument Python function"
)]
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
    let (pairs, trailing) = windows.as_chunks::<2>();
    if !trailing.is_empty() || pairs.iter().any(|w| w[1] < w[0]) {
        return Err(PyValueError::new_err("Expected start/end pairs"));
    }
    let values = py.detach(|| {
        let mut profile = PrefixProfile::with_capacity(distances.len());
        profile.rebuild(&distances, &heights);
        pairs
            .iter()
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
    science::register(m)?;
    landforms::register(m)?;
    surface::register(m)?;
    m.add_function(wrap_pyfunction!(measure::describe_shore, m)?)?;
    dynamics::register(m)?;
    forms::register(m)?;
    streets::register(m)?;
    m.add_function(wrap_pyfunction!(process_seeds, m)?)?;
    m.add_function(wrap_pyfunction!(noise_grid, m)?)?;
    m.add_function(wrap_pyfunction!(profile_drops, m)?)?;
    m.add(
        "EditRejectedError",
        m.py().get_type::<vector::EditRejectedError>(),
    )?;
    m.add_function(wrap_pyfunction!(raster::raster_samples, m)?)?;
    m.add_function(wrap_pyfunction!(raster::wrapping_grid, m)?)?;
    m.add_function(wrap_pyfunction!(raster::terrain_raster, m)?)?;
    m.add_function(wrap_pyfunction!(raster::field_raster, m)?)?;
    m.add_function(wrap_pyfunction!(authoring::vector_catalog, m)?)?;
    m.add_function(wrap_pyfunction!(vector::hex_coverage, m)?)?;
    m.add_function(wrap_pyfunction!(vector::naming_profiles, m)?)?;
    m.add_function(wrap_pyfunction!(vector::culture_names, m)?)?;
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
    overlays::register(m)?;
    m.add_function(wrap_pyfunction!(geometry_wkb, m)?)?;
    m.add_function(wrap_pyfunction!(catalogue_items, m)?)?;
    m.add_function(wrap_pyfunction!(catalogue_weights, m)?)?;
    m.add_function(wrap_pyfunction!(contracts::contract_types, m)?)?;
    #[cfg(feature = "v2")]
    v2::register(m)?;
    Ok(())
}

fn registry() -> Vec<catalogues::Binding> {
    #[cfg(not(feature = "v2"))]
    return catalogues::shared();
    #[cfg(feature = "v2")]
    catalogues::shared()
        .into_iter()
        .chain(v2::catalogues::generation())
        .collect()
}

#[pyfunction]
fn catalogue_items(py: Python<'_>) -> PyResult<String> {
    catalogues::items(py, &registry())
}

#[pyfunction]
fn catalogue_weights(
    py: Python<'_>,
    catalogue: &str,
    inputs: &str,
    values: &str,
) -> PyResult<catalogues::Weights> {
    catalogues::weights(py, &registry(), catalogue, inputs, values)
}

/// Python-authored shapes use the same encoder as native generation.
#[pyfunction]
pub fn geometry_wkb<'py>(
    py: Python<'py>,
    shapes: &Bound<'py, PyAny>,
) -> PyResult<Vec<Bound<'py, PyBytes>>> {
    use atlas_map::Geometry;
    use atlas_spatial::native_map_geometry::NativeMapGeometry;
    use std::io;
    let values: Vec<Geometry> = pythonize::depythonize(shapes)?;
    let buffers = py
        .detach(|| {
            values
                .iter()
                .map(|g| NativeMapGeometry.wkb(g))
                .collect::<io::Result<Vec<_>>>()
        })
        .map_err(|e| PyValueError::new_err(e.to_string()))?;
    Ok(buffers.iter().map(|b| PyBytes::new(py, b)).collect())
}
