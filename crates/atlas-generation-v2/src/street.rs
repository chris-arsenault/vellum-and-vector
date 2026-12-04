//! Street-scale access, holdings, premises and locally supported public works.
use crate::{
    chance::Chance,
    civilization::{Affiliation, LandUse, Trade, WorkingLand},
    geography::Upstream,
    spatial::{xy, Point},
    stage::ProcessFeature,
    urban::{CityLayout, CityProgram, Demand, UrbanInputs, WorkKind},
};
use atlas_map::{
    regions::polygon,
    spatial::{BoundsIndex, Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
mod access;
mod grading;
mod holdings;
mod millrace;
mod premises;
mod services;
pub use access::*;
pub use grading::*;
pub use holdings::*;
pub use millrace::*;
pub use premises::*;
pub use services::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct StreetGround {
    pub woodland: f64,
    pub fertility: f64,
    pub hazard: f64,
}
pub struct StreetInputs<'a> {
    pub urban: &'a UrbanInputs<'a>,
    pub working_land: &'a WorkingLand,
    pub layout: Option<&'a CityLayout>,
    pub program: Option<&'a CityProgram>,
    pub lineage: Lineage,
    pub ground: &'a dyn Fn(Point) -> Result<StreetGround, String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Neighborhood {
    pub id: Id,
    pub district: Option<Id>,
    pub settlement: Id,
    pub tract: Option<Id>,
    pub geometry: Geometry,
    pub demand: Demand,
    pub census: Option<u64>,
    pub wealth: f64,
    pub culture: Option<Id>,
    pub faith: Option<Id>,
    pub farm: Option<LandUse>,
}
impl StreetInputs<'_> {
    fn neighborhoods(&self) -> Result<Vec<Neighborhood>, String> {
        let u = self.urban;
        let k = u.kernel;
        let mut result = Vec::new();
        for s in &u.settlements.centers {
            let market = u.economy.livelihoods.iter().find(|m| m.settlement == s.id);
            let wealth = market.map_or(s.development, |m| m.prosperity);
            let affiliation = |kind| {
                let members = match kind {
                    Affiliation::Faith => &s.community.faiths,
                    _ => &s.community.peoples,
                };
                members
                    .iter()
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|x| x.0)
            };
            let mut add = |id: Id,
                           district,
                           tract,
                           shape: &Geometry,
                           demand,
                           census,
                           farm|
             -> Result<(), String> {
                let Some(g) = k
                    .overlay(shape, u.selection, Overlay::Intersection)?
                    .and_then(polygon)
                else {
                    return Ok(());
                };
                if k.area(&g)? < 1. {
                    return Ok(());
                }
                result.push(Neighborhood {
                    id,
                    district,
                    settlement: s.id,
                    tract,
                    geometry: g,
                    demand,
                    census: if k.relation(u.selection, shape, Predicate::Covers)? {
                        census
                    } else {
                        None
                    },
                    wealth,
                    culture: affiliation(Affiliation::Culture),
                    faith: affiliation(Affiliation::Faith),
                    farm,
                });
                Ok(())
            };
            if let Some(layout) = self.layout {
                for d in layout.districts.iter().filter(|d| d.settlement == s.id) {
                    let mut tracts = layout
                        .tracts
                        .iter()
                        .filter(|t| t.district == d.id)
                        .peekable();
                    if tracts.peek().is_none() {
                        add(
                            d.id,
                            Some(d.id),
                            None,
                            &d.geometry,
                            d.demand,
                            d.population,
                            None,
                        )?;
                    }
                    for t in tracts {
                        add(
                            t.id,
                            Some(d.id),
                            Some(t.id),
                            &t.geometry,
                            t.demand,
                            t.population,
                            None,
                        )?;
                    }
                }
            } else {
                let industry = market
                    .is_some_and(|m| matches!(m.trade, Trade::Craft | Trade::Ore | Trade::Timber));
                let commerce =
                    market.is_some_and(|m| matches!(m.trade, Trade::Transport | Trade::Service));
                let d = Demand {
                    housing: 0.85,
                    work: if industry { 0.95 } else { 0.36 },
                    trade: if commerce { 0.95 } else { 0.22 },
                    civic: 0.16,
                    green: 0.35,
                    access: 0.45,
                    density: s.development.clamp(0.12, 0.88),
                    permeability: 0.6,
                };
                add(s.id, None, None, &s.envelope, d, s.census, None)?;
                for f in self
                    .working_land
                    .tracts
                    .iter()
                    .filter(|f| f.settlement == s.id)
                {
                    if let Some(shape) = k
                        .overlay(&f.geometry, &s.envelope, Overlay::Difference)?
                        .and_then(polygon)
                    {
                        add(
                            f.id,
                            None,
                            Some(f.id),
                            &shape,
                            Demand {
                                density: 0.12,
                                green: 0.85,
                                work: 0.7,
                                ..d
                            },
                            None,
                            Some(f.use_kind),
                        )?;
                    }
                }
            }
        }
        Ok(result)
    }
}
fn pt(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}
fn line(a: Point, b: Point) -> Geometry {
    Geometry::LineString {
        coordinates: vec![Position::XY(a), Position::XY(b)],
    }
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn between(a: Point, b: Point, t: f64) -> Point {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}
fn passage(a: Point, b: Point) -> Geometry {
    if distance(a, b) < 0.01 {
        pt(b)
    } else {
        line(a, b)
    }
}
fn child(parent: Id, key: &str) -> Id {
    Id::v5(parent, key.as_bytes())
}
fn feature(
    id: Id,
    layer: &'static str,
    kind: &str,
    geometry: Geometry,
    attributes: Value,
) -> ProcessFeature {
    ProcessFeature {
        id,
        layer,
        kind: kind.into(),
        geometry,
        attributes,
    }
}
fn shares(v: &[f64]) -> Result<(), String> {
    if v.iter().all(|x| (0.0..=1.).contains(x)) {
        Ok(())
    } else {
        Err("Street proportions must be between zero and one".into())
    }
}
fn positive(v: &[f64]) -> Result<(), String> {
    if v.iter().all(|x| x.is_finite() && *x > 0.) {
        Ok(())
    } else {
        Err("Street dimensions must be finite and positive".into())
    }
}
fn cut(
    k: &dyn SpatialKernel,
    g: Geometry,
    obstacle: &Geometry,
) -> Result<Option<Geometry>, String> {
    k.overlay(&g, obstacle, Overlay::Difference)
        .map(|v| v.and_then(polygon))
}
fn parts(g: Geometry) -> Vec<Geometry> {
    match g {
        Geometry::MultiPolygon { coordinates } => coordinates
            .into_iter()
            .map(|coordinates| Geometry::Polygon { coordinates })
            .collect(),
        Geometry::Polygon { .. } => vec![g],
        _ => vec![],
    }
}
fn traces(g: &Geometry, out: &mut Vec<Vec<Point>>) {
    match g {
        Geometry::LineString { coordinates } => {
            out.push(coordinates.iter().copied().map(xy).collect())
        }
        Geometry::MultiLineString { coordinates } => out.extend(
            coordinates
                .iter()
                .map(|v| v.iter().copied().map(xy).collect()),
        ),
        Geometry::GeometryCollection { geometries } => {
            geometries.iter().for_each(|g| traces(g, out))
        }
        _ => (),
    }
}
fn union(k: &dyn SpatialKernel, mut g: Vec<Geometry>) -> Result<Option<Geometry>, String> {
    match g.len() {
        0 => Ok(None),
        1 => Ok(g.pop()),
        _ => k.union_all(&g),
    }
}
fn water(input: &StreetInputs<'_>) -> Result<Vec<(Id, Geometry, f64)>, String> {
    let u = input.urban;
    let mut out = Vec::new();
    for r in &u.water.reaches {
        if u.kernel
            .relation(&r.geometry, u.selection, Predicate::Intersects)?
        {
            if let Some(g) = u.kernel.buffer(&r.geometry, (r.width_m * 0.5).max(0.5))? {
                out.push((r.id, g, r.width_m));
            }
        }
    }
    for l in &u.water.lakes {
        if u.kernel
            .relation(&l.geometry, u.selection, Predicate::Intersects)?
        {
            out.push((l.id, l.geometry.clone(), f64::INFINITY));
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests;
