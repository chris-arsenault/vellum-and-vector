//! Batch access to the same line and island operations used by generation.
use atlas_catalogue::Closed;
use atlas_chance::{chance::Chance, profile::*};
use atlas_generation_v2::{
    continents::{
        chain::{raise, Measure, Site},
        chain_form::ChainForm,
        coast_form::CoastForm,
    },
    figures::Figured,
    hydrology::cascade_form::CascadeForm,
    landforms::{
        crater_form::CraterForm, edifice_form::EdificeForm, mountain_form::MountainForm,
        rim_form::RimForm,
    },
};
use pyo3::{exceptions::PyValueError, prelude::*};
use pythonize::{depythonize, pythonize};
use serde::Deserialize;
use serde_json::{json, Value};

fn invalid(message: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(message.to_string())
}

fn key<T: Closed>(id: &str) -> PyResult<T> {
    T::from_id(id).ok_or_else(|| invalid(format!("Unknown form {id}")))
}

fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.
}

fn check_lengths(lengths: &[f64]) -> PyResult<()> {
    if lengths.iter().any(|&r| !positive(r)) || lengths.windows(2).any(|p| p[0] >= p[1]) {
        return Err(invalid("Expected positive increasing lengths"));
    }
    Ok(())
}

fn validate(lines: &[Vec<Point>]) -> PyResult<()> {
    if lines
        .iter()
        .any(|l| l.len() < 2 || l.iter().flatten().any(|v| !v.is_finite()))
    {
        return Err(invalid(
            "Each line needs at least two finite coordinate pairs",
        ));
    }
    Ok(())
}

fn character(form: &str, strength: f64) -> PyResult<Character> {
    if !positive(strength) {
        return Err(invalid("Expected positive strength"));
    }
    let (family, id) = form
        .split_once('/')
        .ok_or_else(|| invalid("Expected family/form"))?;
    let item: &dyn Figured = match family {
        "coast" => key::<CoastForm>(id)?.item(),
        "rim" => key::<RimForm>(id)?.item(),
        "edifice" => key::<EdificeForm>(id)?.item(),
        "mountain" => key::<MountainForm>(id)?.item(),
        "crater" => key::<CraterForm>(id)?.item(),
        "brink" => &key::<CascadeForm>(id)?.item().brink,
        "gorge" => &key::<CascadeForm>(id)?.item().gorge,
        _ => return Err(invalid("Unknown profile family")),
    };
    Ok(item.character(strength))
}

type Knots = Vec<(f64, f64)>;
fn curve(data: &Knots) -> PyResult<ScaleCurve> {
    if data.is_empty()
        || data.windows(2).any(|p| p[0].0 >= p[1].0)
        || data
            .iter()
            .any(|&(x, y)| !positive(x) || !y.is_finite() || y < 0.)
    {
        return Err(invalid("Invalid profile knots"));
    }
    Ok(ScaleCurve::new(data))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Figures {
    inlets: Knots,
    capes: Knots,
    roughness: Knots,
    islands: Knots,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    form: String,
    strength: f64,
    from: f64,
    grain: Option<f64>,
    draw: Option<u8>,
    figures: Option<Figures>,
}

impl Part {
    fn read(&self) -> PyResult<Character> {
        let mut c = character(&self.form, self.strength)?;
        if let Some(f) = &self.figures {
            c.inlets.rate = curve(&f.inlets)?;
            c.capes.rate = curve(&f.capes)?;
            c.roughness.amplitude = curve(&f.roughness)?;
            c.detached.rate = curve(&f.islands)?;
        }
        Ok(c)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    points: Vec<Point>,
    parts: Vec<Part>,
}

#[pyfunction]
fn profile_figures<'py>(
    py: Python<'py>,
    form: &str,
    lengths: Vec<f64>,
) -> PyResult<Bound<'py, PyAny>> {
    check_lengths(&lengths)?;
    let sample = |c: &ScaleCurve| lengths.iter().map(|&r| c.at(r)).collect::<Vec<_>>();
    let v = if let Some(id) = form.strip_prefix("chain/") {
        let p = key::<ChainForm>(id)?.item().plan(1.);
        let b = &p.chain.bodies;
        json!({
            "rate": sample(&b.rate),
            "members": sample(&b.members),
            "offset": sample(&b.offset),
            "spread": sample(&b.spread),
            "elongation": sample(&b.elongation),
            "parallel": sample(&b.parallel),
            "regularity": sample(&p.chain.regularity),
            "sizes": sample(&p.chain.sizes),
            "wander": sample(&p.character.roughness.amplitude),
            "taper": p.chain.taper,
            "bow": [p.bow.low, p.bow.high],
            "follow": p.follow,
            "closed": p.closed,
        })
    } else {
        let c = character(form, 1.)?;
        json!({
            "inlets": sample(&c.inlets.rate),
            "capes": sample(&c.capes.rate),
            "roughness": sample(&c.roughness.amplitude),
            "islands": sample(&c.detached.rate),
        })
    };
    Ok(pythonize(py, &v)?)
}

fn runs(r: &Runs) -> Value {
    json!({"perKm": r.per_km, "mouth": r.mouth_m, "depth": r.depth_m, "aspect": r.aspect})
}

fn measures(shore: &Shore, rulers: &[f64]) -> Value {
    let d = describe(shore, rulers);
    let bands = d
        .bands
        .iter()
        .map(|b| {
            json!({
                "ruler": b.ruler_m,
                "length": b.length_m,
                "dimension": b.dimension,
                "persistence": b.persistence,
                "inlets": runs(&b.inlets),
                "capes": runs(&b.capes),
                "nesting": b.nesting,
                "alignment": b.alignment,
            })
        })
        .collect::<Vec<_>>();
    let b = d.bodies;
    json!({
        "bands": bands,
        "bodies": {
            "count": b.count,
            "perKm": b.per_km,
            "logArea": b.log_area,
            "elongation": b.elongation,
            "parallel": b.parallel,
            "offset": b.offset,
            "clustering": b.clustering,
        }
    })
}

#[pyfunction]
fn describe_shore<'py>(
    py: Python<'py>,
    courses: Vec<Vec<Point>>,
    rings: Vec<Vec<Point>>,
    rulers: Vec<f64>,
) -> PyResult<Bound<'py, PyAny>> {
    validate(&courses)?;
    validate(&rings)?;
    check_lengths(&rulers)?;
    if rulers.is_empty() {
        return Err(invalid("Supply rulers"));
    }
    let data = py.detach(|| measures(&Shore { courses, rings }, &rulers));
    Ok(pythonize(py, &data)?)
}

#[pyfunction]
fn shape_profiles<'py>(
    py: Python<'py>,
    lines: &Bound<'py, PyAny>,
    fences: Vec<Vec<Point>>,
    scale: [f64; 3],
    draws: (&str, Vec<i32>),
    rulers: Vec<f64>,
) -> PyResult<Bound<'py, PyAny>> {
    let (stream, seeds) = draws;
    let lines: Vec<Line> = depythonize(lines).map_err(invalid)?;
    let [finest, coarsest, blend] = scale;
    check_lengths(&rulers)?;
    validate(&fences)?;
    if lines.is_empty()
        || !positive(finest)
        || !positive(coarsest)
        || finest > coarsest
        || !positive(blend)
    {
        return Err(invalid("Expected lines and valid shaping scales"));
    }
    let fences = fences
        .into_iter()
        .map(|points| Fence {
            points,
            closed: false,
        })
        .collect::<Vec<_>>();
    let mut characters = Vec::new();
    for line in &lines {
        validate(std::slice::from_ref(&line.points))?;
        if line.parts.is_empty()
            || line
                .parts
                .iter()
                .any(|p| !p.from.is_finite() || p.grain.is_some_and(|x| !x.is_finite()))
            || line.parts.windows(2).any(|p| p[1].from <= p[0].from)
        {
            return Err(invalid("Expected ordered stretches"));
        }
        characters.push(
            line.parts
                .iter()
                .map(Part::read)
                .collect::<PyResult<Vec<_>>>()?,
        );
    }
    let result = py.detach(|| {
        seeds
            .iter()
            .map(|&seed| {
                let setting = Setting {
                    finest,
                    coarsest,
                    blend,
                    field: Chance::named(seed, &format!("{stream}.field")),
                };
                let courses = lines
                    .iter()
                    .zip(&characters)
                    .map(|(line, cs)| {
                        let stretches = line
                            .parts
                            .iter()
                            .enumerate()
                            .map(|(i, p)| {
                                let draw = Chance::named(seed, stream);
                                Stretch {
                                    from: if i == 0 { f64::MIN } else { p.from },
                                    to: line.parts.get(i + 1).map_or(f64::MAX, |p| p.from),
                                    character: &cs[i],
                                    grain: p.grain,
                                    realization: Realization::new(
                                        p.draw.map_or(draw, |key| draw.about(&[key])),
                                    ),
                                }
                            })
                            .collect();
                        Course {
                            points: line.points.clone(),
                            closed: false,
                            stretches,
                        }
                    })
                    .collect::<Vec<_>>();
                let shaped = shape(&courses, &fences, &setting);
                let shore = Shore {
                    courses: shaped.courses,
                    rings: shaped.bodies.into_iter().map(|b| b.ring).collect(),
                };
                if rulers.is_empty() {
                    json!({"courses": shore.courses, "rings": shore.rings})
                } else {
                    measures(&shore, &rulers)
                }
            })
            .collect::<Vec<_>>()
    });
    Ok(pythonize(py, &result)?)
}

fn chain_metrics(rings: &[Vec<Point>]) -> Value {
    let d = describe_chain(rings);
    json!({
        "count": d.count,
        "length": d.length_m,
        "head": d.head_m,
        "bow": d.bow,
        "width": d.width,
        "ring": d.ring,
        "taper": d.taper,
        "sizes": d.sizes,
        "spacing": d.spacing,
        "regularity": d.regularity,
        "elongation": d.elongation,
        "parallel": d.parallel,
    })
}

#[pyfunction]
fn measure_chain<'py>(py: Python<'py>, rings: Vec<Vec<Point>>) -> PyResult<Bound<'py, PyAny>> {
    validate(&rings)?;
    Ok(pythonize(py, &py.detach(|| chain_metrics(&rings)))?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChainFigures {
    rate: Knots,
    regularity: Knots,
    sizes: Knots,
    elongation: Knots,
    taper: f64,
    bow: [f64; 2],
    spread: Knots,
    members: Knots,
    parallel: Knots,
    offset: Knots,
    wander: Knots,
}

#[derive(Deserialize)]
enum Placement {
    Offshore(Vec<(Point, Point)>),
    Plume { head: Point, heading: f64 },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChainInput {
    site: Placement,
    size: f64,
    length: f64,
    finest: f64,
    head: f64,
    outline_step: f64,
    width_fraction: f64,
}

#[pyfunction]
#[pyo3(signature=(profile, placement, draws, measure, figures))]
fn raise_chains<'py>(
    py: Python<'py>,
    profile: (&str, f64),
    placement: &Bound<'py, PyAny>,
    draws: (&str, &str, Vec<i32>),
    measure: bool,
    figures: Option<&Bound<'py, PyAny>>,
) -> PyResult<Bound<'py, PyAny>> {
    let (form, strength) = profile;
    let (stream, key_bytes, seeds) = draws;
    let input: ChainInput = depythonize(placement).map_err(invalid)?;
    let m = Measure {
        size: input.size,
        length: input.length,
        finest: input.finest,
    };
    if ![
        m.size,
        m.length,
        m.finest,
        strength,
        input.head,
        input.outline_step,
    ]
    .into_iter()
    .all(positive)
        || !input.width_fraction.is_finite()
        || input.width_fraction < 0.
    {
        return Err(invalid("Invalid chain dimensions or strength"));
    }
    let site = match input.site {
        Placement::Offshore(points)
            if points.len() >= 2
                && points
                    .iter()
                    .all(|(p, n)| p.iter().chain(n).all(|x| x.is_finite())) =>
        {
            Site::Offshore(points)
        }
        Placement::Plume { head, heading }
            if heading.is_finite() && head.iter().all(|x| x.is_finite()) =>
        {
            Site::Plume { head, heading }
        }
        _ => return Err(invalid("Invalid chain site")),
    };
    let mut p = key::<ChainForm>(form)?.item().plan(strength);
    p.head = input.head;
    if let Some(values) = figures {
        let f: ChainFigures = depythonize(values).map_err(invalid)?;
        if !f.taper.is_finite() || f.bow.iter().any(|x| !x.is_finite()) || f.bow[0] > f.bow[1] {
            return Err(invalid("Invalid chain taper or bow"));
        }
        let b = &mut p.chain.bodies;
        b.rate = curve(&f.rate)?;
        b.members = curve(&f.members)?;
        b.offset = curve(&f.offset)?;
        b.spread = curve(&f.spread)?;
        b.elongation = curve(&f.elongation)?;
        b.parallel = curve(&f.parallel)?;
        p.chain.regularity = curve(&f.regularity)?;
        p.chain.sizes = curve(&f.sizes)?;
        p.character.roughness.amplitude = curve(&f.wander)?;
        p.chain.taper = f.taper;
        p.bow = atlas_catalogue::Span::new(f.bow[0], f.bow[1]);
    }
    let results = py.detach(|| {
        seeds
            .iter()
            .map(|&seed| {
                let r = raise(
                    &site,
                    &p,
                    m,
                    Chance::named(seed, stream).about(key_bytes.as_bytes()),
                );
                let Some(r) = r else {
                    return if measure {
                        chain_metrics(&[])
                    } else {
                        json!({"courses": [], "rings": []})
                    };
                };
                let step = r
                    .islands
                    .iter()
                    .map(|b| b.wide * input.width_fraction)
                    .reduce(f64::min)
                    .unwrap_or_default()
                    .max(input.outline_step);
                let rings = r
                    .islands
                    .iter()
                    .map(|b| outline(b, step))
                    .collect::<Vec<_>>();
                if measure {
                    chain_metrics(&rings)
                } else {
                    json!({"courses": [r.course], "rings": rings})
                }
            })
            .collect::<Vec<_>>()
    });
    Ok(pythonize(py, &results)?)
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(profile_figures, m)?)?;
    m.add_function(wrap_pyfunction!(shape_profiles, m)?)?;
    m.add_function(wrap_pyfunction!(describe_shore, m)?)?;
    m.add_function(wrap_pyfunction!(measure_chain, m)?)?;
    m.add_function(wrap_pyfunction!(raise_chains, m)?)?;
    Ok(())
}
