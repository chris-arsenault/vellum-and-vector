//! Each call runs a complete grid operation with native iteration buffers.
use crate::measure::positive;
use crate::science::{dimensions, optional_vector, records, samples, vector};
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
fn spill_paths<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    heights: PyBuffer<f64>,
    flags: PyBuffer<f64>,
    wraps: bool,
) -> PyResult<(
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
    Bound<'py, PyBytes>,
)> {
    let h = grid(py, shape, heights)?;
    let mask = grid(py, shape, flags)?;
    if h.len() > i32::MAX as usize {
        return Err(PyValueError::new_err("Too many cells for packed paths"));
    }
    let (level, receiver, rank) = py.detach(|| physical_grid::spill_paths(&h, &mask, shape, wraps));
    Ok((
        samples(py, &level)?,
        PyBytes::new(py, bytemuck::cast_slice(&receiver)),
        PyBytes::new(py, bytemuck::cast_slice(&rank)),
    ))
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

/// West, south, east and north of a raster.
struct Extent([f64; 4]);
impl Extent {
    fn encloses_ground(&self) -> bool {
        let [w, s, e, n] = self.0;
        positive(e - w) && positive(n - s)
    }
}

/// How a ridge falls away from its crest and peaks.
struct RidgeFall {
    crest: f64,
    peak: f64,
    decay: f64,
    age: f64,
    asymmetry: f64,
}
impl RidgeFall {
    fn physical(&self) -> bool {
        let spread = [self.crest, self.peak, self.decay];
        spread.into_iter().all(positive) && self.age.is_finite() && self.asymmetry.is_finite()
    }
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
    let [crest, peak, decay, age, asymmetry] = controls;
    let fall = RidgeFall {
        crest,
        peak,
        decay,
        age,
        asymmetry,
    };
    if !Extent(bounds).encloses_ground() || !fall.physical() {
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
            bounds.into(),
            shape[0],
            shape[1],
            &lines,
            peaks,
            &x,
            &y,
            (crest, peak, decay),
            (age, asymmetry),
            &mut ridge,
            &mut rock,
        )
    });
    Ok((samples(py, &ridge)?, samples(py, &rock)?))
}

#[pyfunction]
fn raster_segments<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    data: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let raw = optional_vector(py, data)?;
    let segments: Vec<_> = records::<6>(&raw)?
        .iter()
        .map(|&[x, y, u, v, a, b]| ([x, y], [u, v], a, b))
        .collect();
    let count = shape[0].saturating_mul(shape[1]);
    dimensions(shape, count)?;
    let mut grid = Vec::new();
    grid.try_reserve_exact(count)
        .map_err(|_| PyValueError::new_err("Invalid raster dimensions"))?;
    grid.resize(count, 0.);
    py.detach(|| physical_grid::rasterize_segments(&segments, &mut grid, shape[0], shape[1]));
    samples(py, &grid)
}

/// A radial response: how far it reaches and where its shoulder breaks.
struct Falloff {
    scale: f64,
    base: f64,
    shoulder: f64,
    power: f64,
}
impl Falloff {
    fn reaches(&self) -> bool {
        positive(self.scale) && positive(self.power)
    }
    fn proportioned(&self) -> bool {
        (0.0..=1.0).contains(&self.base) && (0.0..1.0).contains(&self.shoulder)
    }
}

#[pyfunction]
fn project_profile<'py>(
    py: Python<'py>,
    shape: [usize; 2],
    field: PyBuffer<f64>,
    normals: (PyBuffer<f64>, PyBuffer<f64>),
    buckets: u16,
    controls: [f64; 4],
    exponential: bool,
) -> PyResult<Bound<'py, PyBytes>> {
    let f = grid(py, shape, field)?;
    let nx = grid(py, shape, normals.0)?;
    let ny = grid(py, shape, normals.1)?;
    let [scale, base, shoulder, power] = controls;
    let falloff = Falloff {
        scale,
        base,
        shoulder,
        power,
    };
    if buckets == 0 || !falloff.reaches() || !falloff.proportioned() {
        return Err(PyValueError::new_err("Invalid profile"));
    }
    let mut out = vec![0.; f.len()];
    py.detach(|| {
        physical_grid::profile_max_edt(
            &f,
            &nx,
            &ny,
            shape[0],
            shape[1],
            usize::from(buckets),
            &mut GridScratch::default(),
            &mut out,
            physical_grid::radial_profile(controls, exponential),
        )
    });
    samples(py, &out)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(gaussian, m)?)?;
    m.add_function(wrap_pyfunction!(incise, m)?)?;
    m.add_function(wrap_pyfunction!(drainage, m)?)?;
    m.add_function(wrap_pyfunction!(spill_paths, m)?)?;
    m.add_function(wrap_pyfunction!(talus, m)?)?;
    m.add_function(wrap_pyfunction!(raster_segments, m)?)?;
    m.add_function(wrap_pyfunction!(project_profile, m)?)?;
    m.add_function(wrap_pyfunction!(ridge, m)?)?;
    Ok(())
}
