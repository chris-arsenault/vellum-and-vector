//! One overlay per batch of cuts or additions to a bounded surface.
use atlas_chance::chance::Chance;
use atlas_map::{
    spatial::{Overlay, SpatialKernel},
    Bounds, Geometry, Position,
};
use atlas_spatial::geometry::NativeGeos;
use pyo3::{exceptions::PyValueError, prelude::*, types::PyBytes};

type Point = [f64; 2];
type Polygon = Vec<Vec<Point>>;
fn unpack(g: Geometry, out: &mut Vec<Polygon>) {
    match g {
        Geometry::Polygon { coordinates } => out.push(points(coordinates)),
        Geometry::MultiPolygon { coordinates } => out.extend(coordinates.into_iter().map(points)),
        Geometry::GeometryCollection { geometries } => {
            for g in geometries {
                unpack(g, out)
            }
        }
        _ => {}
    }
}

fn points(poly: Vec<Vec<Position>>) -> Polygon {
    poly.into_iter()
        .map(|line| {
            line.into_iter()
                .map(|p| {
                    let c = p.coordinates();
                    [c[0], c[1]]
                })
                .collect()
        })
        .collect()
}

fn ring(mut line: Vec<Point>) -> PyResult<Vec<Position>> {
    if line.len() < 3 || line.iter().flatten().any(|v| !v.is_finite()) {
        return Err(PyValueError::new_err("Invalid polygon ring"));
    }
    if line.first() != line.last() {
        line.push(line[0])
    }
    Ok(line.into_iter().map(|[x, y]| Position::xy(x, y)).collect())
}

#[pyfunction]
fn polygon_overlay(
    py: Python<'_>,
    land: Vec<Polygon>,
    pieces: Polygon,
    add: bool,
    half: f64,
    precision: f64,
) -> PyResult<Vec<Polygon>> {
    py.detach(move || {
        let invalid = PyValueError::new_err;
        let k = NativeGeos::new(precision).map_err(invalid)?;
        let mut land = Geometry::MultiPolygon {
            coordinates: land
                .into_iter()
                .map(|p| p.into_iter().map(ring).collect())
                .collect::<PyResult<_>>()?,
        };
        let pieces = pieces
            .into_iter()
            .map(|p| {
                Ok(Geometry::Polygon {
                    coordinates: vec![ring(p)?],
                })
            })
            .collect::<PyResult<Vec<_>>>()?;
        if let Some(all) = k.union_all(&pieces).map_err(invalid)? {
            if let Some(next) = k
                .overlay(
                    &land,
                    &all,
                    if add {
                        Overlay::Union
                    } else {
                        Overlay::Difference
                    },
                )
                .map_err(invalid)?
            {
                land = next
            }
        }
        if let Some(next) = k
            .clip_by_rect(&land, Bounds(-half, -half, half, half))
            .map_err(invalid)?
        {
            land = next
        }
        let mut out = vec![];
        unpack(land, &mut out);
        Ok(out)
    })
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
    crate::science::samples(py, &values)
}

pub(super) fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(polygon_overlay, m)?)?;
    m.add_function(wrap_pyfunction!(unit_draws, m)?)?;
    Ok(())
}
