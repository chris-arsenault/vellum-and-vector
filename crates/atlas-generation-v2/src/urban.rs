//! District intent and principal works within accepted settlement envelopes.
use crate::{
    chance::Chance,
    civilization::{
        Cultures, Economy, Opportunity, RegionalPlaces, RegionalWays, Settlement, Settlements,
    },
    geography::Upstream,
    hydrology::WaterNetwork,
    spatial::{at, xy, Point},
    stage::ProcessFeature,
};
use atlas_map::{
    spatial::{Overlay, Predicate, SpatialKernel},
    Geometry, Id, Position,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

mod catalogue;
mod character;
mod layout;
mod partition;
mod program;
mod ways;
pub use catalogue::*;
pub use character::*;
pub use layout::*;
pub use program::*;

pub struct UrbanInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub selection: &'a Geometry,
    pub settlements: &'a Settlements,
    pub economy: &'a Economy,
    pub cultures: &'a Cultures,
    pub ways: &'a RegionalWays,
    pub places: &'a RegionalPlaces,
    pub water: &'a WaterNetwork,
    pub wildlife: Option<&'a crate::ecology::Wildlife>,
    pub opportunities: &'a [Opportunity],
    pub height: &'a dyn Fn(Point) -> Result<f64, String>,
}
impl UrbanInputs<'_> {
    fn body(&self, s: &Settlement) -> Result<Option<Geometry>, String> {
        self.kernel
            .overlay(&s.envelope, self.selection, Overlay::Intersection)
            .and_then(|g| area_only(self.kernel, g))
    }
    fn selected_water(&self, body: &Geometry) -> Result<Vec<(Id, Geometry)>, String> {
        let k = self.kernel;
        let mut water = Vec::new();
        for r in &self.water.reaches {
            if let Some(bank) = self
                .water
                .landforms
                .iter()
                .find(|f| f.cause == r.id && f.kind == "channel-surface")
            {
                if k.relation(&bank.geometry, body, Predicate::Intersects)? {
                    water.push((r.id, bank.geometry.clone()));
                }
                continue;
            }
            if !k.relation(&r.geometry, body, Predicate::Intersects)? {
                continue;
            }
            let surface = match &r.geometry {
                Geometry::Polygon { .. } | Geometry::MultiPolygon { .. } => {
                    Some(r.geometry.clone())
                }
                _ => k.buffer(&r.geometry, (r.width_m * 0.5).max(1.))?,
            };
            if let Some(g) = surface {
                water.push((r.id, g));
            }
        }
        for l in &self.water.lakes {
            if k.relation(&l.geometry, body, Predicate::Intersects)? {
                water.push((l.id, l.geometry.clone()));
            }
        }
        Ok(water)
    }
}
fn area_only(k: &dyn SpatialKernel, g: Option<Geometry>) -> Result<Option<Geometry>, String> {
    match g {
        Some(g @ (Geometry::Polygon { .. } | Geometry::MultiPolygon { .. }))
            if k.area(&g)? > 0. =>
        {
            Ok(Some(g))
        }
        Some(Geometry::GeometryCollection { geometries }) => {
            let mut areas = Vec::new();
            for part in geometries {
                if let Some(shape) = area_only(k, Some(part))? {
                    areas.push(shape);
                }
            }
            union(k, &areas)
        }
        _ => Ok(None),
    }
}
fn union(k: &dyn SpatialKernel, parts: &[Geometry]) -> Result<Option<Geometry>, String> {
    match parts {
        [] => Ok(None),
        [g] => Ok(Some(g.clone())),
        _ => k.union_all(parts),
    }
}
fn child(id: Id, label: &str) -> Id {
    Id::v5(id, label.as_bytes())
}
fn point(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}
fn line(points: &[Point]) -> Geometry {
    Geometry::LineString {
        coordinates: points.iter().copied().map(Position::XY).collect(),
    }
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn shares(v: &[f64]) -> Result<(), String> {
    if v.iter().all(|s| (0.0..=1.).contains(s)) {
        Ok(())
    } else {
        Err("Urban control shares must lie between zero and one".into())
    }
}
fn feature(
    id: Id,
    layer: &'static str,
    kind: &str,
    geometry: Geometry,
    attributes: serde_json::Value,
) -> ProcessFeature {
    ProcessFeature {
        id,
        layer,
        kind: kind.into(),
        geometry,
        attributes,
    }
}
#[cfg(test)]
mod tests;
