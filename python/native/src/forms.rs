//! Batched adapters for parameterized shapes. All choices and draw names come from Python.
use crate::measure::positive;
use crate::science::{records, vector};
use atlas_catalogue::Span;
use atlas_chance::{
    chance::Chance,
    forms::{body, chain, planar},
    profile::{
        self, shape, Character, Course, Detached, Fence, Motif, Realization, Roughness, ScaleCurve,
        Setting, Stretch, Variation,
    },
};
use pyo3::{buffer::PyBuffer, exceptions::PyValueError, prelude::*, types::PyBytes};

fn invalid() -> PyErr {
    PyValueError::new_err("Invalid geometry, curve or physical band")
}

/// A curve over wavelength as Python sends it.
#[derive(FromPyObject)]
struct Knots(Vec<(f64, f64)>);
impl Knots {
    fn physical(&self) -> bool {
        self.0.iter().all(|&(x, y)| positive(x) && y.is_finite())
    }
    fn increasing(&self) -> bool {
        self.0.windows(2).all(|p| p[0].0 < p[1].0)
    }
    fn curve(self) -> PyResult<ScaleCurve> {
        if self.0.is_empty() || !self.physical() || !self.increasing() {
            return Err(invalid());
        }
        Ok(ScaleCurve::new(&self.0))
    }
}

/// A trait at one physical length, as the shaper reads it.
#[pyfunction]
fn value_at_length(points: Knots, metres: f64) -> PyResult<f64> {
    Ok(points.curve()?.at(metres))
}

type Profile = (
    [Knots; 6],
    Vec<f64>,
    [Knots; 7],
    [Knots; 7],
    [Knots; 7],
    [f64; 2],
);
type Layout = (Profile, bool, [f64; 2], [f64; 4], Knots, Knots, f64);
fn motif([rate, aspect, spread, taper, wander, lean, grain]: [Knots; 7]) -> PyResult<Motif> {
    Ok(Motif {
        rate: rate.curve()?,
        aspect: aspect.curve()?,
        spread: spread.curve()?,
        taper: taper.curve()?,
        wander: wander.curve()?,
        lean: lean.curve()?,
        grain: grain.curve()?,
    })
}
fn profile_data(
    (
        [amplitude, cusp, skew, patchiness, grain, facet],
        facets,
        inlets,
        capes,
        [rate, members, offset, spread, elongation, parallel, alignment],
        [variation, coupling],
    ): Profile,
) -> PyResult<Character> {
    Ok(Character {
        roughness: Roughness {
            amplitude: amplitude.curve()?,
            cusp: cusp.curve()?,
            skew: skew.curve()?,
            patchiness: patchiness.curve()?,
            grain: grain.curve()?,
            facet: facet.curve()?,
            facets,
        },
        inlets: motif(inlets)?,
        capes: motif(capes)?,
        detached: Detached {
            rate: rate.curve()?,
            members: members.curve()?,
            offset: offset.curve()?,
            spread: spread.curve()?,
            elongation: elongation.curve()?,
            parallel: parallel.curve()?,
            grain: alignment.curve()?,
        },
        variation: Variation {
            spread: variation,
            coupling,
        },
    })
}
fn layout(
    (p, closed, [low, high], [reach, follow, standoff, head], regularity, sizes, taper): Layout,
) -> PyResult<chain::Plan> {
    let mut character = profile_data(p)?;
    let bodies = std::mem::replace(&mut character.detached, Detached::none());
    Ok(chain::Plan {
        closed,
        bow: Span::new(low, high),
        reach,
        follow,
        standoff,
        head,
        character,
        chain: profile::Chain {
            bodies,
            regularity: regularity.curve()?,
            sizes: sizes.curve()?,
            taper,
        },
    })
}

#[pyfunction]
fn keyed_draws<'py>(
    py: Python<'py>,
    seed: u64,
    stream: &str,
    keys: Vec<u64>,
    count: usize,
    normal: bool,
) -> Buffer<'py> {
    let draw = Chance::for_seed(seed, stream);
    let values: Vec<f64> = py.detach(|| {
        keys.into_iter()
            .flat_map(|key| {
                let row = draw.about(&key.to_le_bytes());
                (0..count).map(move |i| {
                    if normal {
                        row.bell([i as f64, 0.])
                    } else {
                        row.unit([i as f64, 0.])
                    }
                })
            })
            .collect()
    });
    PyBytes::new(py, bytemuck::cast_slice(&values))
}
type Buffer<'a> = Bound<'a, PyBytes>;
type Reach = (f64, f64, usize, u64, Option<f64>);
type CourseInput = (PyBuffer<f64>, bool, Vec<Reach>);
type Courses<'py> = (Vec<Buffer<'py>>, Vec<(usize, Buffer<'py>)>);
fn points(py: Python<'_>, buf: PyBuffer<f64>) -> PyResult<Vec<[f64; 2]>> {
    let data = vector(py, buf)?;
    let rows = records::<2>(&data)?;
    if rows.len() < 2 {
        return Err(invalid());
    }
    Ok(rows.to_vec())
}

#[pyfunction]
fn shape_courses<'py>(
    py: Python<'py>,
    seed: u64,
    streams: (&str, &str),
    profiles: Vec<Profile>,
    bands: Vec<(usize, f64, f64)>,
    lines: Vec<CourseInput>,
    fixed: Vec<(PyBuffer<f64>, bool)>,
) -> PyResult<Courses<'py>> {
    if bands
        .iter()
        .any(|(_, lo, hi)| !lo.is_finite() || !hi.is_finite() || *lo <= 0. || hi < lo)
    {
        return Err(invalid());
    }
    if bands
        .iter()
        .try_fold(0usize, |n, (count, _, _)| n.checked_add(*count))
        != Some(lines.len())
    {
        return Err(invalid());
    }
    let characters = profiles
        .into_iter()
        .map(profile_data)
        .collect::<PyResult<Vec<_>>>()?;
    let draw = Chance::for_seed(seed, streams.0);
    let field = Chance::for_seed(seed, streams.1);
    let mut courses = Vec::new();
    for (buf, closed, runs) in lines {
        let mut stretches = Vec::new();
        for (from, to, form, key, grain) in runs {
            if !from.is_finite() || !to.is_finite() || to <= from {
                return Err(invalid());
            }
            stretches.push(Stretch {
                from,
                to,
                grain,
                character: characters.get(form).ok_or_else(invalid)?,
                realization: Realization::new(draw.about(&key.to_le_bytes())),
            });
        }
        courses.push(Course {
            points: points(py, buf)?,
            closed,
            stretches,
        });
    }
    let mut fences = Vec::new();
    for (buf, closed) in fixed {
        fences.push(Fence {
            points: points(py, buf)?,
            closed,
        });
    }
    let (lines, bodies) = py.detach(|| {
        let mut lines = Vec::new();
        let mut bodies = Vec::new();
        for (count, finest, coarsest) in bands {
            let offset = lines.len();
            let setting = Setting {
                finest,
                coarsest,
                blend: coarsest,
                field,
            };
            let result = shape(&courses[offset..offset + count], &fences, &setting);
            lines.extend(result.courses);
            bodies.extend(
                result
                    .bodies
                    .into_iter()
                    .map(|b| (b.course + offset, b.ring)),
            );
        }
        (lines, bodies)
    });
    let pack = |line: &[[f64; 2]]| PyBytes::new(py, bytemuck::cast_slice(line));
    Ok((
        lines.iter().map(|l| pack(l)).collect(),
        bodies.iter().map(|(i, ring)| (*i, pack(ring))).collect(),
    ))
}

type ChainInput = (u64, usize, [f64; 3], PyBuffer<f64>);
type ChainOutput<'py> = (Buffer<'py>, Buffer<'py>, Vec<Buffer<'py>>);
fn measures(items: &[profile::Laid]) -> Vec<[f64; 5]> {
    items
        .iter()
        .map(|b| [b.centre[0], b.centre[1], b.long, b.wide, b.bearing])
        .collect()
}
#[pyfunction]
fn grow_courses<'py>(
    py: Python<'py>,
    seed: u64,
    stream: &str,
    plans: Vec<Layout>,
    specs: Vec<ChainInput>,
) -> PyResult<Vec<Option<ChainOutput<'py>>>> {
    let plans = plans
        .into_iter()
        .map(layout)
        .collect::<PyResult<Vec<_>>>()?;
    let mut batch = Vec::new();
    let draw = Chance::for_seed(seed, stream);
    for (key, i, [size, length, finest], buf) in specs {
        if ![size, length, finest]
            .iter()
            .all(|v| v.is_finite() && *v > 0.)
        {
            return Err(invalid());
        }
        let data = vector(py, buf)?;
        let site = if let &[x, y, heading] = data.as_slice() {
            chain::Site::Radial {
                head: [x, y],
                heading,
            }
        } else {
            chain::Site::Offset(
                records::<4>(&data)?
                    .iter()
                    .map(|&[x, y, u, v]| ([x, y], [u, v]))
                    .collect(),
            )
        };
        batch.push((
            site,
            plans.get(i).ok_or_else(invalid)?,
            chain::Measure {
                size,
                length,
                finest,
            },
            draw.about(&key.to_le_bytes()),
        ));
    }
    let results = py.detach(|| {
        batch
            .into_iter()
            .map(|(site, plan, m, roll)| {
                let raised = chain::raise(&site, plan, m, roll)?;
                let rings = raised
                    .bodies
                    .iter()
                    .map(|b| profile::outline(b, m.finest / 2.))
                    .collect::<Vec<_>>();
                Some((raised.course, measures(&raised.bodies), rings))
            })
            .collect::<Vec<_>>()
    });
    Ok(results
        .into_iter()
        .map(|r| {
            r.map(|(line, items, rings)| {
                (
                    PyBytes::new(py, bytemuck::cast_slice(&line)),
                    PyBytes::new(py, bytemuck::cast_slice(&items)),
                    rings
                        .iter()
                        .map(|r| PyBytes::new(py, bytemuck::cast_slice(r)))
                        .collect(),
                )
            })
        })
        .collect())
}

type Placement = (u64, usize, bool, f64, f64, PyBuffer<f64>);
#[pyfunction]
fn lay_bodies<'py>(
    py: Python<'py>,
    seed: u64,
    stream: &str,
    plans: Vec<Layout>,
    specs: Vec<Placement>,
) -> PyResult<Vec<Buffer<'py>>> {
    let plans = plans
        .into_iter()
        .map(layout)
        .collect::<PyResult<Vec<_>>>()?;
    let draw = Chance::for_seed(seed, stream);
    let mut batch = Vec::new();
    for (key, i, closed, head, least, line) in specs {
        if ![head, least].iter().all(|x| x.is_finite() && *x > 0.) {
            return Err(invalid());
        }
        batch.push((
            points(py, line)?,
            closed,
            &plans.get(i).ok_or_else(invalid)?.chain,
            head,
            least,
            draw.about(&key.to_le_bytes()),
        ));
    }
    let groups = py.detach(|| {
        batch
            .into_iter()
            .map(|(line, closed, layout, head, least, roll)| {
                measures(&profile::lay(&line, closed, layout, head, least, roll))
            })
            .collect::<Vec<_>>()
    });
    Ok(groups
        .iter()
        .map(|g| PyBytes::new(py, bytemuck::cast_slice(g)))
        .collect())
}

type Primitive = (String, [f64; 2], [f64; 2], f64, f64, [f64; 3]);
#[pyfunction]
fn planar_rings<'py>(py: Python<'py>, specs: Vec<Primitive>) -> PyResult<Vec<Buffer<'py>>> {
    let rings = py.detach(|| {
        specs
            .into_iter()
            .map(|(kind, c, [rx, ry], angle, step, parameters)| {
                if ![rx, ry, step].iter().all(|v| v.is_finite() && *v > 0.)
                    || ![c[0], c[1], angle]
                        .iter()
                        .chain(&parameters)
                        .all(|v| v.is_finite())
                {
                    return Err(invalid());
                }
                Ok(match kind.as_str() {
                    "oval" => planar::oval(c, (rx, ry), angle, step),
                    "bowed" => planar::bowed_oval(c, (rx, ry), angle, step, parameters),
                    "arc" => planar::arc(
                        c,
                        (rx, ry),
                        angle,
                        parameters,
                        (parameters[1] * rx.max(ry) / step).ceil().max(10.) as usize,
                    ),
                    _ => return Err(invalid()),
                })
            })
            .collect::<PyResult<Vec<_>>>()
    })?;
    Ok(rings
        .iter()
        .map(|r| PyBytes::new(py, bytemuck::cast_slice(r)))
        .collect())
}

#[derive(Clone, Copy)]
struct Surface {
    left: f64,
    period: Option<f64>,
}
impl atlas_chance::forms::body::Surface for Surface {
    fn dx(&self, x: f64) -> f64 {
        self.period.map_or(x, |w| x - (x / w).round() * w)
    }
    fn sample(&self, [x, y]: [f64; 2], f: impl Fn([f64; 2]) -> f64) -> f64 {
        let Some(w) = self.period else {
            return f([x, y]);
        };
        let t = (x - self.left).rem_euclid(w) / w;
        let p = self.left + t * w;
        let a = f([p, y]);
        a + (f([p - w, y]) - a) * t * t * (3. - 2. * t)
    }
}

/// Caller-owned cells. Negative clearance masks an unavailable one.
struct Lattice {
    corner: [f64; 2],
    cell: [f64; 2],
    cols: usize,
    wraps: bool,
    clearance: Vec<f64>,
}
impl Lattice {
    /// Whole rows of cells, one for each site.
    fn covers(&self, sites: usize) -> bool {
        self.cols != 0
            && self.clearance.len() == sites
            && self.clearance.len().is_multiple_of(self.cols)
    }
    fn measured(&self) -> bool {
        self.cell.iter().all(|&v| positive(v)) && self.corner.iter().all(|v| v.is_finite())
    }
    fn resolution(&self) -> f64 {
        (self.cell[0] * self.cell[1]).sqrt()
    }
    fn surface(&self) -> Surface {
        Surface {
            left: self.corner[0],
            period: self.wraps.then_some(self.cols as f64 * self.cell[0]),
        }
    }
    fn clearance_at(&self, [x, y]: [f64; 2]) -> Option<f64> {
        let across = ((x - self.corner[0]) / self.cell[0]).floor();
        let col = if self.wraps {
            across.rem_euclid(self.cols as f64)
        } else {
            across
        };
        let row = ((y - self.corner[1]) / self.cell[1]).floor();
        let rows = self.clearance.len() / self.cols;
        if !(0. ..self.cols as f64).contains(&col) || !(0. ..rows as f64).contains(&row) {
            return None;
        }
        let room = self.clearance[row as usize * self.cols + col as usize];
        (room >= 0.).then_some(room)
    }
}

/// Evaluate a single calibrated plan over a caller-owned lattice. Negative
/// clearance masks unavailable cells. All form walks read this array locally.
#[pyfunction]
fn grow_skeleton<'py>(
    py: Python<'py>,
    spec: (u64, &str, [f64; 2], f64),
    plan: ([[f64; 2]; 10], [f64; 3], i32),
    grid: ([f64; 4], usize, bool),
    sites: PyBuffer<f64>,
    clearance: PyBuffer<f64>,
) -> PyResult<(Buffer<'py>, Buffer<'py>, Buffer<'py>)> {
    let (seed, stream, core, area) = spec;
    let (ranges, [bend_share, form_amplitude, target_held], max_extra) = plan;
    let [blocks, secondary_share, apart, spine, arms, arm_length, arm_root, arm_tip_share, neck_share, form_wavelength_m] =
        ranges.map(|[lo, hi]| Span::new(lo, hi));
    let facts = body::Plan {
        blocks,
        secondary_share,
        apart,
        spine,
        arms,
        arm_length,
        arm_root,
        arm_tip_share,
        neck_share,
        form_wavelength_m,
        bend_share,
        form_amplitude,
        target_held,
        max_extra,
    };
    let draw = Chance::for_seed(seed, stream);
    let ([x, y, dx, dy], cols, wraps) = grid;
    let lattice = Lattice {
        corner: [x, y],
        cell: [dx, dy],
        cols,
        wraps,
        clearance: vector(py, clearance)?,
    };
    let coords = points(py, sites)?;
    if !lattice.covers(coords.len()) || !lattice.measured() {
        return Err(invalid());
    }
    if !positive(area) || core.iter().any(|v| !v.is_finite()) {
        return Err(invalid());
    }
    let surface = lattice.surface();
    let (scores, reach, limbs) = py.detach(|| {
        let body = body::plan_for(&facts, core, area, draw, lattice.resolution(), |p| {
            lattice.clearance_at(p)
        });
        let scores: Vec<_> = coords
            .iter()
            .map(|&p| body.score(surface, core, p))
            .collect();
        let reach: Vec<_> = coords
            .iter()
            .map(|&p| body.reach(surface, core, p))
            .collect();
        let limbs: Vec<_> = body
            .limbs
            .iter()
            .map(|l| [l.a[0], l.a[1], l.b[0], l.b[1], l.wa, l.wb])
            .collect();
        (scores, reach, limbs)
    });
    Ok((
        PyBytes::new(py, bytemuck::cast_slice(&scores)),
        PyBytes::new(py, bytemuck::cast_slice(&reach)),
        PyBytes::new(py, bytemuck::cast_slice(&limbs)),
    ))
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(weighted_ranks, m)?)?;
    m.add_function(wrap_pyfunction!(value_at_length, m)?)?;
    m.add_function(wrap_pyfunction!(noise_fields, m)?)?;
    m.add_function(wrap_pyfunction!(frequency_bands, m)?)?;
    m.add_function(wrap_pyfunction!(rough_ovals, m)?)?;
    m.add_function(wrap_pyfunction!(keyed_draws, m)?)?;
    m.add_function(wrap_pyfunction!(grow_skeleton, m)?)?;
    m.add_function(wrap_pyfunction!(planar_rings, m)?)?;
    m.add_function(wrap_pyfunction!(shape_courses, m)?)?;
    m.add_function(wrap_pyfunction!(grow_courses, m)?)?;
    m.add_function(wrap_pyfunction!(lay_bodies, m)?)?;
    Ok(())
}
/// Evaluate a stack of noise fields at the same coordinates, one row per key.
#[pyfunction]
fn noise_fields<'py>(
    py: Python<'py>,
    stream: &str,
    keys: Vec<u64>,
    sites: PyBuffer<f64>,
    wavelength: f64,
    octaves: usize,
) -> PyResult<Buffer<'py>> {
    if !wavelength.is_finite() || wavelength <= 0. || octaves == 0 {
        return Err(invalid());
    }
    let data = vector(py, sites)?;
    let points = records::<2>(&data)?;
    let values: Vec<_> = py.detach(|| {
        keys.into_iter()
            .flat_map(|key| {
                let field = Chance::for_seed(key, stream).noise(wavelength, octaves);
                points.iter().map(move |&p| field.signed(p))
            })
            .collect()
    });
    Ok(PyBytes::new(py, bytemuck::cast_slice(&values)))
}

#[pyfunction]
fn frequency_bands<'py>(
    py: Python<'py>,
    sites: PyBuffer<f64>,
    bands: Vec<(u64, f64, f64)>,
    fidelity: f64,
) -> PyResult<Buffer<'py>> {
    let data = vector(py, sites)?;
    let points = records::<2>(&data)?;
    if !fidelity.is_finite()
        || fidelity <= 0.
        || bands
            .iter()
            .any(|(_, w, a)| !w.is_finite() || *w <= 0. || !a.is_finite())
    {
        return Err(invalid());
    }
    let values: Vec<f64> = py.detach(|| {
        points
            .iter()
            .map(|&p| {
                bands
                    .iter()
                    .map(|&(key, w, a)| a * atlas_chance::chance::sampled_band(key, p, w, fidelity))
                    .sum()
            })
            .collect()
    });
    Ok(PyBytes::new(py, bytemuck::cast_slice(&values)))
}

type Lobe = (u64, [f64; 2], [f64; 2], f64, f64);
#[pyfunction]
fn rough_ovals<'py>(
    py: Python<'py>,
    stream: &str,
    specs: Vec<Lobe>,
    spectrum: (usize, usize, f64),
) -> PyResult<Vec<Buffer<'py>>> {
    let (samples, octaves, persistence) = spectrum;
    if samples < 3 || octaves == 0 || !persistence.is_finite() {
        return Err(invalid());
    }
    let groups = py.detach(|| {
        specs
            .into_iter()
            .map(|(seed, center, radii, angle, strength)| {
                let field = atlas_chance::chance::Fractal::new(
                    Chance::for_seed(seed, stream),
                    1.,
                    octaves,
                    2.,
                    persistence,
                    atlas_chance::chance::FractalShape::Fbm,
                )
                .map_err(|_| invalid())?;
                Ok(planar::rough_oval(
                    center, radii, angle, strength, samples, &field,
                ))
            })
            .collect::<PyResult<Vec<_>>>()
    })?;
    Ok(groups
        .iter()
        .map(|g| PyBytes::new(py, bytemuck::cast_slice(g)))
        .collect())
}

/// Stable, weighted preference order for each independent row. Zero weights exclude an option.
#[pyfunction]
fn weighted_ranks(
    py: Python<'_>,
    seed: u64,
    stream: &str,
    rows: Vec<(u64, Vec<(u64, f64)>)>,
) -> PyResult<Vec<Vec<u64>>> {
    let draw = Chance::for_seed(seed, stream);
    py.detach(|| {
        rows.into_iter()
            .map(|(key, options)| {
                let n = options.len();
                draw.about(&key.to_le_bytes())
                    .weighted_sample(options, n)
                    .map_err(PyValueError::new_err)
            })
            .collect()
    })
}
