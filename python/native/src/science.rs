//! Bulk numerical operations for Python callers. Borrow Python memory only while attached.
use atlas_chance::chance::{Chance, GaussianSpectrum, Observation};
use pyo3::{buffer::PyBuffer, exceptions::PyValueError, prelude::*, types::PyBytes};

pub(super) fn vector(py: Python<'_>, data: PyBuffer<f64>) -> PyResult<Vec<f64>> {
    if data.dimensions() != 1 || !data.is_c_contiguous() {
        return Err(PyValueError::new_err("Expected a contiguous vector"));
    }
    let values = data.to_vec(py)?;
    if values.is_empty() || values.iter().any(|x| !x.is_finite()) {
        return Err(PyValueError::new_err("Expected finite samples"));
    }
    Ok(values)
}

pub(super) fn samples<'py>(py: Python<'py>, values: &[f64]) -> PyResult<Bound<'py, PyBytes>> {
    if !values.iter().all(|v| v.is_finite()) {
        return Err(PyValueError::new_err("Non-finite numerical result"));
    }
    Ok(PyBytes::new(py, bytemuck::cast_slice(values)))
}

pub(super) fn records<const N: usize>(data: &[f64]) -> PyResult<&[[f64; N]]> {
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
    seeds: [i32; 2],
    lengths: [f64; 2],
    bearing: f64,
    modes: u16,
    points: PyBuffer<f64>,
    pins: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let points = vector(py, points)?;
    let points = records::<2>(&points)?;
    let pins = optional_vector(py, pins)?;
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
                Chance::named(seeds[0], "relief.spectrum"),
                lengths,
                bearing,
                usize::from(modes),
            )?;
            let field = basis.draw(Chance::named(seeds[1], "relief.realization"), &observations)?;
            Ok(points.iter().map(|&p| field.sample(p)).collect())
        })
        .map_err(PyValueError::new_err)?;
    samples(py, &result)
}

#[pyfunction]
fn unit_draws<'py>(
    py: Python<'py>,
    seed: i32,
    stream: &str,
    keys: Vec<String>,
    start: u64,
    count: usize,
) -> PyResult<Bound<'py, PyBytes>> {
    let chance = keys
        .iter()
        .fold(Chance::named(seed, stream), |c, k| c.about(k.as_bytes()));
    let values = py.detach(|| {
        (0..count)
            .map(|i| chance.unit([start as f64 + i as f64, 0.]))
            .collect::<Vec<_>>()
    });
    samples(py, &values)
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(unit_draws, m)?)?;
    m.add_function(wrap_pyfunction!(conditioned, m)?)?;
    m.add_function(wrap_pyfunction!(fractal, m)?)?;
    m.add_function(wrap_pyfunction!(cellular, m)?)?;
    m.add_function(wrap_pyfunction!(gabor, m)?)?;
    m.add_function(wrap_pyfunction!(branches, m)?)?;
    m.add_function(wrap_pyfunction!(spectrum, m)?)?;
    m.add_function(wrap_pyfunction!(cascade, m)?)?;
    m.add_function(wrap_pyfunction!(events, m)?)?;
    m.add_function(wrap_pyfunction!(patch_ranks, m)?)?;
    m.add_function(wrap_pyfunction!(competitive_growth, m)?)?;
    m.add_function(wrap_pyfunction!(front_contest, m)?)?;
    m.add_function(wrap_pyfunction!(claim_ground, m)?)?;
    m.add_function(wrap_pyfunction!(bounded_walks, m)?)?;
    m.add_function(wrap_pyfunction!(patch_draw, m)?)?;
    Ok(())
}

use atlas_chance::chance::{dla_tree, Cellular, Fractal, FractalShape, Gabor, GaborControl};
use atlas_map::Bounds;

#[pyfunction]
fn fractal<'py>(
    py: Python<'py>,
    seed: i32,
    points: PyBuffer<f64>,
    spectrum: (f64, u16, f64, f64),
    mode: &str,
    ridge: [f64; 2],
    pixel_span: f64,
) -> PyResult<Bound<'py, PyBytes>> {
    let [offset, gain] = ridge;
    let shape = match mode {
        "fbm" => FractalShape::Fbm,
        "billow" => FractalShape::Turbulence,
        "ridged" if offset.is_finite() && gain.is_finite() => {
            FractalShape::SignalRidges { offset, gain }
        }
        _ => {
            return Err(PyValueError::new_err(
                "Invalid fractal mode or ridge controls",
            ))
        }
    };
    if !pixel_span.is_finite() || pixel_span < 0. {
        return Err(PyValueError::new_err("Invalid pixel span"));
    }
    let points = vector(py, points)?;
    let points = records::<2>(&points)?;
    let (length, count, lacunarity, hurst) = spectrum;
    let field = Fractal::new(
        Chance::named(seed, "lab.fractal"),
        length,
        usize::from(count),
        lacunarity,
        hurst,
        shape,
    )
    .map_err(PyValueError::new_err)?;
    let values = py.detach(|| {
        points
            .iter()
            .map(|&p| field.sample(p, pixel_span))
            .collect::<Vec<_>>()
    });
    samples(py, &values)
}

#[pyfunction]
fn cellular<'py>(
    py: Python<'py>,
    seed: i32,
    points: PyBuffer<f64>,
    spacing: f64,
) -> PyResult<Bound<'py, PyBytes>> {
    let points = vector(py, points)?;
    let points = records::<2>(&points)?;
    let field = Cellular::new(Chance::named(seed, "lab.cellular"), spacing)
        .map_err(PyValueError::new_err)?;
    let values = py.detach(|| {
        points
            .iter()
            .flat_map(|&p| {
                let s = field.sample(p);
                [s.nearest, s.second]
            })
            .collect::<Vec<_>>()
    });
    samples(py, &values)
}

pub(super) fn dimensions([rows, cols]: [usize; 2], n: usize) -> PyResult<()> {
    if rows < 2 || cols < 2 || rows.checked_mul(cols) != Some(n) {
        return Err(PyValueError::new_err(
            "Expected a matching grid of at least 2 by 2",
        ));
    }
    Ok(())
}

#[pyfunction]
fn gabor<'py>(
    py: Python<'py>,
    seed: i32,
    shape: [usize; 2],
    bounds: [f64; 4],
    sigma: f64,
    impulses: f64,
    controls: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let values = vector(py, controls)?;
    let guides = records::<3>(&values)?;
    dimensions(shape, guides.len())?;
    let [rows, cols] = shape;
    let [w, s, e, n] = bounds;
    let dx = (e - w) / (cols - 1) as f64;
    let dy = (n - s) / (rows - 1) as f64;
    if !dx.is_finite() || !dy.is_finite() || guides.iter().any(|g| g[1] <= 0.) {
        return Err(PyValueError::new_err("Invalid window or wavelength"));
    }
    let result = py
        .detach(|| -> Result<Vec<_>, &'static str> {
            // A kernel occupies a cell of side 3 sigma. Extend edge controls into the halo.
            let field = Gabor::window(
                Chance::named(seed, "lab.gabor"),
                Bounds(w, s, e, n),
                sigma,
                impulses / (9. * sigma * sigma),
                |[x, y]| {
                    let col = (((x - w) / dx).round() as usize).min(cols - 1);
                    let row = (((y - s) / dy).round() as usize).min(rows - 1);
                    let [bearing, wavelength, amplitude] = guides[row * cols + col];
                    GaborControl {
                        bearing,
                        wavelength,
                        amplitude,
                    }
                },
            )?;
            (0..guides.len())
                .map(|i| {
                    field
                        .sample([
                            (w + (i % cols) as f64 * dx).min(e),
                            (s + (i / cols) as f64 * dy).min(n),
                        ])
                        .ok_or("Point outside Gabor window")
                })
                .collect()
        })
        .map_err(PyValueError::new_err)?;
    samples(py, &result)
}

#[pyfunction]
fn branches<'py>(
    py: Python<'py>,
    seed: i32,
    n: usize,
    stick: PyBuffer<f64>,
    spawn: PyBuffer<f64>,
    root: usize,
    limits: [usize; 2],
) -> PyResult<(Bound<'py, PyBytes>, Bound<'py, PyBytes>)> {
    let stick = vector(py, stick)?;
    let spawn = vector(py, spawn)?;
    dimensions([n, n], stick.len())?;
    if limits[0] >= stick.len()
        || root >= stick.len()
        || spawn.len() != stick.len()
        || spawn.iter().any(|v| *v < 0.)
    {
        return Err(PyValueError::new_err(
            "Invalid particle count, branch root or spawn weights",
        ));
    }
    let tree = py
        .detach(|| {
            dla_tree(
                Chance::named(seed, "lab.branches"),
                n,
                &stick,
                &spawn,
                &[root],
                limits[0],
                limits[1],
            )
        })
        .map_err(PyValueError::new_err)?;
    let mut segments = Vec::new();
    for (k, p) in tree.parent.iter().enumerate() {
        if let Some(j) = *p {
            segments.extend(tree.positions[j]);
            segments.extend(tree.positions[k]);
            segments.extend([tree.hierarchy[j], tree.hierarchy[k]]);
        }
    }
    let junctions: Vec<_> = tree
        .junctions
        .iter()
        .flat_map(|&j| {
            let [x, y] = tree.positions[j];
            [x, y, tree.hierarchy[j]]
        })
        .collect();
    Ok((samples(py, &segments)?, samples(py, &junctions)?))
}

pub(super) fn optional_vector(py: Python<'_>, data: PyBuffer<f64>) -> PyResult<Vec<f64>> {
    if data.item_count() == 0 && data.dimensions() == 1 {
        Ok(Vec::new())
    } else {
        vector(py, data)
    }
}

use atlas_chance::chance::{Field, LognormalCascade, PatchPyramid, PowerSpectrum};

#[pyfunction]
#[pyo3(signature=(seed,side,beta,stream="lab.spectrum"))]
fn spectrum<'py>(
    py: Python<'py>,
    seed: i32,
    side: u16,
    beta: f64,
    stream: &str,
) -> PyResult<Bound<'py, PyBytes>> {
    let tile = py
        .detach(|| {
            PowerSpectrum(beta).tile(Chance::named(seed, stream), [usize::from(side); 2], [1.; 2])
        })
        .map_err(PyValueError::new_err)?;
    samples(py, &tile)
}

#[pyfunction]
fn cascade<'py>(
    py: Python<'py>,
    seed: i32,
    shape: [usize; 2],
    mean: PyBuffer<f64>,
    loadings: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let base = vector(py, mean)?;
    dimensions(shape, base.len())?;
    let [rows, cols] = shape;
    let gains = vector(py, loadings)?;
    let field = LognormalCascade::field(
        Chance::named(seed, "lab.cascade"),
        [0.; 2],
        0.5,
        1_f64.into(),
        gains.into_iter().map(Field::from),
    )
    .map_err(PyValueError::new_err)?;
    let values = py.detach(|| {
        base.iter()
            .enumerate()
            .map(|(i, v)| {
                let location = [
                    ((i % cols) as f64 + 0.5) / cols as f64,
                    ((i / cols) as f64 + 0.5) / rows as f64,
                ];
                v * field.sample(location)
            })
            .collect::<Vec<_>>()
    });
    samples(py, &values)
}

#[pyfunction]
fn events<'py>(
    py: Python<'py>,
    seed: i32,
    shape: [usize; 2],
    bounds: [f64; 4],
    intensity: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let rates = vector(py, intensity)?;
    dimensions(shape, rates.len())?;
    if rates.iter().any(|&v| v < 0.) {
        return Err(PyValueError::new_err("Expected nonnegative intensities"));
    }
    let [rows, cols] = shape;
    let [w, s, e, n] = bounds;
    let upper = rates.iter().copied().fold(0., f64::max);
    let points = py
        .detach(|| {
            Chance::named(seed, "lab.events").poisson_points(
                0,
                Bounds(w, s, e, n),
                upper,
                |[x, y]| {
                    let ix =
                        (((x - w) / (e - w) * (cols - 1) as f64).round() as usize).min(cols - 1);
                    let iy =
                        (((y - s) / (n - s) * (rows - 1) as f64).round() as usize).min(rows - 1);
                    rates[iy * cols + ix]
                },
            )
        })
        .map_err(PyValueError::new_err)?;
    samples(py, points.as_flattened())
}

#[pyfunction]
fn patch_draw<'py>(
    py: Python<'py>,
    seed: i32,
    width: usize,
    exemplar: PyBuffer<f64>,
    target: PyBuffer<f64>,
    mask: PyBuffer<f64>,
    settings: (usize, usize, usize, usize),
    sigmas: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let exemplar = vector(py, exemplar)?;
    let target = vector(py, target)?;
    let mask = vector(py, mask)?;
    let sigmas = vector(py, sigmas)?;
    if mask.len() != target.len() || mask.iter().any(|&m| m != 0. && m != 1.) {
        return Err(PyValueError::new_err(
            "Expected a binary mask covering the target",
        ));
    }
    let (side, stride, levels, sweeps) = settings;
    let values = py
        .detach(|| {
            let stream = Chance::named(seed, "terrain realization");
            let known = target
                .iter()
                .zip(mask)
                .map(|(&v, m)| (m == 1.).then_some(v))
                .collect::<Vec<_>>();
            PatchPyramid::from_exemplar(&exemplar, width, side, stride, levels)?
                .inpaint(stream, width, &known, &sigmas, sweeps)
        })
        .map_err(PyValueError::new_err)?;
    samples(py, &values)
}

#[pyfunction]
fn competitive_growth<'py>(
    py: Python<'py>,
    sites: PyBuffer<f64>,
    links: PyBuffer<f64>,
    rates: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let mut sites = records::<2>(&vector(py, sites)?)?.to_vec();
    let links = vector(py, links)?;
    let rates = vector(py, rates)?;
    let links = records::<4>(&links)?;
    let rates = records::<2>(&rates)?;
    py.detach(|| atlas_hpc::compete(&mut sites, links, rates))
        .map_err(PyValueError::new_err)?;
    samples(py, sites.as_flattened())
}

/// Fronts with their own pace over raster cells. See `atlas_hpc::contest`.
#[pyfunction]
fn front_contest<'py>(
    py: Python<'py>,
    sites: PyBuffer<f64>,
    links: PyBuffer<f64>,
    pace: PyBuffer<f64>,
) -> PyResult<Bound<'py, PyBytes>> {
    let mut sites = records::<2>(&vector(py, sites)?)?.to_vec();
    let links = vector(py, links)?;
    let pace = vector(py, pace)?;
    let links = records::<8>(&links)?;
    py.detach(|| atlas_hpc::contest(&mut sites, links, &pace))
        .map_err(PyValueError::new_err)?;
    samples(py, sites.as_flattened())
}

/// One body grown outward from its seat. See `atlas_hpc::claim`.
#[pyfunction]
fn claim_ground(
    py: Python<'_>,
    links: PyBuffer<f64>,
    pace: PyBuffer<f64>,
    seat: usize,
    count: usize,
) -> PyResult<Vec<usize>> {
    let links = vector(py, links)?;
    let pace = vector(py, pace)?;
    let links = records::<8>(&links)?;
    py.detach(|| atlas_hpc::claim(links, &pace, seat, count))
        .map_err(PyValueError::new_err)
}

#[pyfunction]
fn patch_ranks<'py>(
    py: Python<'py>,
    sites: PyBuffer<f64>,
    groups: Vec<(u64, f64, usize)>,
    octaves: usize,
) -> PyResult<Bound<'py, PyBytes>> {
    use atlas_chance::chance::Patches;
    let data = vector(py, sites)?;
    let mut points = records::<2>(&data)?;
    let mut values = Vec::with_capacity(points.len());
    py.detach(|| {
        for (key, scale, count) in groups {
            if !scale.is_finite() || scale <= 0. || octaves == 0 || count > points.len() {
                return Err("Invalid patch group");
            }
            let field = Patches::of(Chance::for_seed(key, "patches").noise(scale, octaves));
            values.extend(points[..count].iter().map(|&p| field.rank(p)));
            points = &points[count..];
        }
        if !points.is_empty() {
            return Err("Ungrouped points");
        }
        Ok(())
    })
    .map_err(PyValueError::new_err)?;
    samples(py, &values)
}

#[pyfunction]
fn bounded_walks<'py>(
    py: Python<'py>,
    seed: u64,
    starts: Vec<([f64; 3], usize)>,
    barriers: PyBuffer<f64>,
    fan: Vec<f64>,
    gait: [f64; 4],
    field: (f64, usize, f64),
) -> PyResult<Vec<Bound<'py, PyBytes>>> {
    use atlas_chance::chance::{Stride, Walker, Whims};
    let edges = vector(py, barriers)?;
    let edges = records::<4>(&edges)?;
    let [reach, whim, drift, span] = gait;
    if reach <= 0. || span <= 0. || field.0 <= 0. || field.1 == 0 {
        return Err(PyValueError::new_err("Invalid stride or field"));
    }
    let courses = py.detach(|| {
        let stride = Stride {
            fan: &fan,
            whim,
            drift,
            span,
        };
        let draw = Chance::for_seed(seed, "bounded walks");
        let noise = draw.noise(field.0, field.1);
        starts
            .into_iter()
            .enumerate()
            .map(|(i, ([x, y, heading], steps))| {
                let local = draw.nth(i as i32);
                let winds = Whims {
                    turn: local.nth(1),
                    drift: local.nth(2),
                };
                Walker {
                    point: [x, y],
                    heading,
                }
                .bounded(&stride, winds, (steps, reach), edges, |p| {
                    field.2 * noise.signed(p)
                })
            })
            .collect::<std::io::Result<Vec<_>>>()
    })?;
    courses
        .iter()
        .map(|p| samples(py, p.as_flattened()))
        .collect()
}
