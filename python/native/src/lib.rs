//! Packed, native-endian f64 in row-major order. Borrowed buffers never cross detach.
#[cfg(feature = "v2")]
mod authoring;
#[cfg(feature = "v2")]
mod catalogues;
#[cfg(feature = "v2")]
mod contracts;
#[cfg(feature = "v2")]
mod drafts;
mod dynamics;
mod forms;
mod landforms;
mod measure;
#[cfg(feature = "v2")]
mod overlays;
#[cfg(feature = "v2")]
mod planning;
#[cfg(feature = "v2")]
mod profiles;
#[cfg(feature = "v2")]
mod publication;
#[cfg(feature = "v2")]
mod raster;
#[cfg(feature = "v2")]
mod regions;
mod science;
mod surface;
#[cfg(feature = "v2")]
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

#[cfg(feature = "v2")]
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
    m.add_function(wrap_pyfunction!(process_seeds, m)?)?;
    m.add_function(wrap_pyfunction!(noise_grid, m)?)?;
    m.add_function(wrap_pyfunction!(profile_drops, m)?)?;
    #[cfg(feature = "v2")]
    register_host(m)?;
    Ok(())
}

#[cfg(feature = "v2")]
fn register_host(m: &Bound<'_, PyModule>) -> PyResult<()> {
    profiles::register(m)?;
    overlays::register(m)?;
    m.add_class::<drafts::NativeDraft>()?;
    m.add_function(wrap_pyfunction!(publication::geometry_wkb, m)?)?;
    m.add_function(wrap_pyfunction!(catalogues::catalogue_items, m)?)?;
    m.add_function(wrap_pyfunction!(catalogues::catalogue_weights, m)?)?;
    m.add("EditRejected", m.py().get_type::<vector::EditRejected>())?;
    m.add_function(wrap_pyfunction!(raster::raster_samples, m)?)?;
    m.add_function(wrap_pyfunction!(raster::terrain_raster, m)?)?;
    m.add_function(wrap_pyfunction!(raster::field_raster, m)?)?;
    m.add_function(wrap_pyfunction!(authoring::vector_catalog, m)?)?;
    m.add_function(wrap_pyfunction!(vector::hex_coverage, m)?)?;
    m.add_function(wrap_pyfunction!(authoring::authoring_catalog, m)?)?;
    m.add_function(wrap_pyfunction!(authoring::paint_terrain, m)?)?;
    m.add_function(wrap_pyfunction!(authoring::restore_terrain, m)?)?;
    m.add_function(wrap_pyfunction!(vector::floor_shell, m)?)?;
    m.add_function(wrap_pyfunction!(vector::plan_edit, m)?)?;
    m.add_function(wrap_pyfunction!(vector::mark_edit, m)?)?;
    m.add_function(wrap_pyfunction!(contracts::contract_types, m)?)?;
    m.add_function(wrap_pyfunction!(structure_vocabulary, m)?)?;
    m.add_function(wrap_pyfunction!(regions::check_regions, m)?)?;
    m.add_function(wrap_pyfunction!(regions::put_region, m)?)?;
    m.add_function(wrap_pyfunction!(regions::region_choices, m)?)?;
    m.add_function(wrap_pyfunction!(regions::draw_region, m)?)?;
    Ok(())
}
