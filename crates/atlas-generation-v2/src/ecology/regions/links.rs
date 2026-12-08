//! Which natural regions meet, along how long an edge, of what kind, and where the edge
//! is lowest: the pass a walker crossing from one to the other takes.
use super::*;

/// What parts two neighbouring regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Edge {
    /// Only a climate line.
    Climate,
    /// A change of rock.
    Rock,
    /// A landform's edge: a range's foot, a plateau's or a basin's rim, an ice cap, a
    /// river's plain.
    Landform,
}
/// Two regions that meet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    /// The regions' places in the map's list.
    pub a: u32,
    pub b: u32,
    pub length_m: f64,
    pub edge: Edge,
    /// The lowest ground along the shared edge, and its height.
    pub pass: Point,
    pub pass_m: f64,
}
/// The links between `regions`, the shared edges read for their lowest ground every
/// `step` metres by `height`.
pub(super) fn links(
    k: &dyn SpatialKernel,
    regions: &[NaturalRegion],
    height: &dyn Fn(Point) -> Result<f64, String>,
    step: f64,
) -> Result<Vec<Link>, String> {
    let bounds: Vec<Bounds> = regions
        .iter()
        .map(|r| k.bounds(&r.geometry))
        .collect::<Result<_, _>>()?;
    let mut buffered: Vec<Option<Option<Geometry>>> = vec![None; regions.len()];
    let mut out = vec![];
    for a in 0..regions.len() {
        let Some(edge) = k.boundary(&regions[a].geometry)? else {
            continue;
        };
        for b in a + 1..regions.len() {
            let (x, y) = (bounds[a], bounds[b]);
            if x.2 < y.0 || y.2 < x.0 || x.3 < y.1 || y.3 < x.1 {
                continue;
            }
            if buffered[b].is_none() {
                buffered[b] = Some(k.buffer(&regions[b].geometry, 1.)?);
            }
            let Some(near) = buffered[b].as_ref().and_then(|g| g.as_ref()) else {
                continue;
            };
            let Some(shared) = k.overlay(&edge, near, Overlay::Intersection)? else {
                continue;
            };
            let length_m = k.length(&shared)?;
            if length_m <= 0. {
                continue;
            }
            let (pass, pass_m) = lowest(&shared, height, step)?;
            out.push(Link {
                a: a as u32,
                b: b as u32,
                length_m,
                edge: kind(&regions[a].character, &regions[b].character),
                pass,
                pass_m,
            });
        }
    }
    Ok(out)
}
/// What parts two regions: a landform's edge, then a change of rock, else the climate.
fn kind(a: &Character, b: &Character) -> Edge {
    if a.relief != b.relief || a.landform != b.landform {
        Edge::Landform
    } else if a.crust != b.crust {
        Edge::Rock
    } else {
        Edge::Climate
    }
}
/// The lowest point along `line`, read every `step` metres.
fn lowest(
    line: &Geometry,
    height: &dyn Fn(Point) -> Result<f64, String>,
    step: f64,
) -> Result<(Point, f64), String> {
    let mut best: Option<(Point, f64)> = None;
    for p in along(line, step) {
        let h = height(p)?;
        if best.is_none_or(|b| h < b.1) {
            best = Some((p, h));
        }
    }
    best.ok_or_else(|| "A shared edge has no course".into())
}
pub(super) use crate::spatial::points_along as along;
