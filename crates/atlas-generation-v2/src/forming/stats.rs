//! What a set of formed places is like, in numbers a test can hold a margin to and a
//! person can read for a real map: how many, how large, how much of the ground they
//! cover, whether they overlap or leave gaps, how closely their edges keep to a line, and
//! how rough their edges are.
use super::*;
use atlas_map::{spatial::Overlay, Position};

#[derive(Clone, Debug, Default)]
pub struct Statistics {
    pub count: usize,
    /// The places' areas in km²: least, median, mean, greatest.
    pub km2: [f64; 4],
    /// The share of the ground the places cover.
    pub covered: f64,
    /// Ground two places both hold, and ground of the area none holds, in km².
    pub overlap_km2: f64,
    pub gap_km2: f64,
    /// The share of the given line's length that has an edge of the places within the
    /// given distance: how closely the places keep to it.
    pub follows: Option<f64>,
    /// The places' edge length over the length of the same edges read every
    /// `smooth_m`: one for straight edges, more the rougher they are.
    pub roughness: f64,
    /// The places' edge length in metres, the ground's edge left out.
    pub edge_m: f64,
}

/// The statistics of `places` on `ground`; `line` with a distance in metres measures
/// how closely their edges keep to it.
pub fn statistics(
    k: &dyn SpatialKernel,
    places: &[Place],
    ground: &Geometry,
    line: Option<(&Geometry, f64)>,
    smooth_m: f64,
) -> Result<Statistics, String> {
    let areas: Vec<f64> = places.iter().map(|p| p.km2).collect();
    let (covered, overlap_km2, gap_km2) = cover(k, places, ground)?;
    let edges = edges(k, places, ground)?;
    let mut length = 0.;
    let mut smooth = 0.;
    for e in &edges {
        length += k.length(e)?;
        smooth += read_every(e, smooth_m);
    }
    Ok(Statistics {
        count: areas.len(),
        km2: quantiles(areas),
        covered,
        overlap_km2,
        gap_km2,
        follows: match line {
            Some((l, d)) => Some(follows(k, &edges, l, d)?),
            None => None,
        },
        roughness: if length > 0. {
            length / smooth.max(f64::MIN_POSITIVE)
        } else {
            1.
        },
        edge_m: length,
    })
}
/// Least, median, mean and greatest of `areas`.
fn quantiles(mut areas: Vec<f64>) -> [f64; 4] {
    // hpc-exempt: one area per place, sorted once for its quantiles.
    areas.sort_by(f64::total_cmp);
    let n = areas.len();
    if n == 0 {
        return [0.; 4];
    }
    [
        areas[0],
        areas[n / 2],
        areas.iter().sum::<f64>() / n as f64,
        areas[n - 1],
    ]
}
/// The share of `ground` the places cover, the ground two of them hold and the ground
/// none holds, in km².
fn cover(
    k: &dyn SpatialKernel,
    places: &[Place],
    ground: &Geometry,
) -> Result<(f64, f64, f64), String> {
    let ground_km2 = k.area(ground)? / 1e6;
    let shapes: Vec<Geometry> = places.iter().map(|p| p.geometry.clone()).collect();
    let Some(union) = (if shapes.is_empty() {
        None
    } else {
        k.union_all(&shapes)?
    }) else {
        return Ok((0., 0., ground_km2));
    };
    let held_km2 = k
        .overlay(&union, ground, Overlay::Intersection)?
        .map_or(Ok(0.), |g| k.area(&g).map(|a| a / 1e6))?;
    let total: f64 = places.iter().map(|p| p.km2).sum();
    Ok((
        held_km2 / ground_km2.max(f64::MIN_POSITIVE),
        (total - k.area(&union)? / 1e6).max(0.),
        (ground_km2 - held_km2).max(0.),
    ))
}
/// The places' edges, the ground's own edge left out.
fn edges(
    k: &dyn SpatialKernel,
    places: &[Place],
    ground: &Geometry,
) -> Result<Vec<Geometry>, String> {
    let rim = match k.boundary(ground)? {
        Some(b) => k.buffer(&b, 1.)?,
        None => None,
    };
    let mut out = vec![];
    for p in places {
        let Some(b) = k.boundary(&p.geometry)? else {
            continue;
        };
        out.extend(match &rim {
            Some(r) => k.overlay(&b, r, Overlay::Difference)?,
            None => Some(b),
        });
    }
    Ok(out)
}
/// The share of `line`'s length with one of `edges` within `d` metres.
fn follows(
    k: &dyn SpatialKernel,
    edges: &[Geometry],
    line: &Geometry,
    d: f64,
) -> Result<f64, String> {
    let line_m = k.length(line)?;
    let band = match k.union_all(edges)? {
        Some(all) => k.buffer(&all, d)?,
        None => None,
    };
    let near = match band {
        Some(band) => k
            .overlay(line, &band, Overlay::Intersection)?
            .map_or(Ok(0.), |x| k.length(&x))?,
        None => 0.,
    };
    Ok(near / line_m.max(f64::MIN_POSITIVE))
}

/// The length of a line's paths read only every `step` metres along them.
fn read_every(g: &Geometry, step: f64) -> f64 {
    let paths: Vec<Vec<Point>> = match g {
        Geometry::LineString { coordinates } => vec![coordinates.iter().map(|&p| xy(p)).collect()],
        Geometry::MultiLineString { coordinates } => coordinates
            .iter()
            .map(|l| l.iter().map(|&p| xy(p)).collect())
            .collect(),
        Geometry::GeometryCollection { geometries } => {
            return geometries.iter().map(|g| read_every(g, step)).sum();
        }
        _ => vec![],
    };
    let mut total = 0.;
    for path in paths {
        let mut along = 0.;
        let mut next = step;
        let mut last = match path.first() {
            Some(&p) => p,
            None => continue,
        };
        let mut kept = last;
        for w in path.windows(2) {
            let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            while along + d >= next && d > 0. {
                let t = (next - along) / d;
                let p = [
                    w[0][0] + t * (w[1][0] - w[0][0]),
                    w[0][1] + t * (w[1][1] - w[0][1]),
                ];
                total += (p[0] - kept[0]).hypot(p[1] - kept[1]);
                kept = p;
                next += step;
            }
            along += d;
            last = w[1];
        }
        total += (last[0] - kept[0]).hypot(last[1] - kept[1]);
    }
    total
}
fn xy(p: Position) -> Point {
    crate::spatial::xy(p)
}
