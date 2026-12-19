//! Physical shape measurements shared by both harnesses.
use atlas_chance::profile::{describe, Point, Runs, Shore};
use pyo3::{exceptions::PyValueError, prelude::*};
use pythonize::pythonize;
use serde_json::{json, Value};
fn invalid(msg: &str) -> PyErr {
    PyValueError::new_err(msg.to_string())
}
pub(super) fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.
}
pub(super) fn check_lengths(lengths: &[f64]) -> PyResult<()> {
    if lengths.iter().any(|&r| !positive(r)) || lengths.windows(2).any(|p| p[0] >= p[1]) {
        return Err(invalid("Expected positive increasing lengths"));
    }
    Ok(())
}

pub(super) fn validate(lines: &[Vec<Point>]) -> PyResult<()> {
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

fn runs(r: &Runs) -> Value {
    json!({"perKm": r.per_km, "mouth": r.mouth_m, "depth": r.depth_m, "aspect": r.aspect})
}

pub(super) fn measures(shore: &Shore, rulers: &[f64]) -> Value {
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
pub(super) fn describe_shore<'py>(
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
