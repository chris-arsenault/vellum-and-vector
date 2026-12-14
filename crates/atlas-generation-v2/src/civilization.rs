//! Inhabited places, working land, affiliations and the connections between them.
use crate::{
    chance::Chance,
    elevation::Terrain,
    spatial::{span, xy, Point},
    stage::ProcessFeature,
};
use atlas_map::{
    regions::{as_geometry, polygon, rectangle},
    spatial::{AreaMask, Overlay, Predicate, SpatialIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

mod affiliation;
pub mod ancestries;
pub mod catalogues;
pub mod chronicle;
mod crossings_works;
mod landmarks_family;
mod livelihood;
mod peoples;
mod places;
mod provisioning;
mod settlements;
mod settlements_family;
mod ways;
mod works;
pub use affiliation::*;
pub use catalogues::Living;
pub use chronicle::{ChronicleControls, WorldChronicle};
pub use crossings_works::{
    CrossingWorkDomain, CrossingWorkForm, CrossingWorkFormFacts, CrossingWorkSetting,
    CROSSING_WORK_FORMS,
};
pub use landmarks_family::{
    LandmarkDomain, LandmarkForm, LandmarkFormFacts, LandmarkSetting, LANDMARK_FORMS,
};
pub use livelihood::*;
pub use peoples::*;
pub use places::*;
pub(crate) use provisioning::TractMeta;
pub use provisioning::*;
pub use settlements::*;
pub use settlements_family::{
    SettlementDomain, SettlementForm, SettlementFormFacts, SettlementSetting, SETTLEMENT_FORMS,
};
pub use ways::*;
pub use works::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    World,
    Region,
    City,
    Street,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpportunityKind {
    Mineral,
    Timber,
    Fish,
    Game,
    Peat,
    Spring,
    Hazard,
    Fire,
    Pressure,
    Aurora,
    Greenwood,
    Salt,
    Veil,
    Hallowed,
}
#[derive(Clone, Debug)]
pub struct Opportunity {
    pub id: Id,
    pub geometry: Geometry,
    pub kind: OpportunityKind,
    pub strength: f64,
}
#[derive(Clone, Debug)]
pub struct Waterway {
    pub id: Id,
    pub geometry: Geometry,
    pub outlet: Option<Point>,
    pub discharge: f64,
}
impl Waterway {
    fn bank_radius(&self) -> f64 {
        match self.geometry {
            Geometry::LineString { .. } | Geometry::MultiLineString { .. } => {
                (1.4 * self.discharge.max(0.).sqrt()).clamp(1., 350.)
            }
            _ => 0.,
        }
    }
}
pub struct CivilInputs<'a> {
    pub rivers: &'a [Waterway],
    pub opportunities: &'a [Opportunity],
}
/// Spatial indexes and terrain queries shared by the processes of one candidate.
pub struct Domain<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub detail: Detail,
    pub lineage: Lineage,
    inputs: &'a CivilInputs<'a>,
    outline: Geometry,
    land: Option<Rc<dyn AreaMask>>,
    water: Box<dyn SpatialIndex + 'a>,
    height: Box<dyn Fn(Point) -> Result<f64, String> + 'a>,
    wrap: Option<f64>,
}
impl<'a> Domain<'a> {
    pub fn new(
        k: &'a dyn SpatialKernel,
        terrain: &'a Terrain,
        detail: Detail,
        lineage: Lineage,
        inputs: &'a CivilInputs<'a>,
    ) -> Result<Self, String> {
        let frame = terrain.frame;
        let outline = terrain
            .footprint
            .as_ref()
            .map(as_geometry)
            .unwrap_or_else(|| rectangle(frame));
        let world = terrain.coordinates();
        let sampler = terrain.evaluator(k)?;
        let detail_map = terrain.detail();
        // Landmasses are mostly separate pieces of land: they are dissolved only where they
        // meet (copies across a wrapping seam), each cut to the frame, and to a footprint
        // only where the map has one.
        let mut dry = Vec::new();
        for m in &terrain.continents.land {
            let local =
                atlas_publication::features::chart::working(&m.geometry, frame, world.width(), k)?;
            let cut = match terrain.footprint {
                Some(_) => k.overlay(&local, &outline, Overlay::Intersection)?,
                None => k.clip_by_rect(&local, frame)?,
            };
            dry.extend(
                cut.and_then(polygon)
                    .iter()
                    .flat_map(atlas_map::regions::parts),
            );
        }
        let land = crate::spatial::gather(k, dry)?
            .map(|g| k.prepare_area(&g))
            .transpose()?;
        Ok(Self {
            kernel: k,
            frame,
            detail,
            lineage,
            inputs,
            outline,
            land,
            water: k.index(
                &inputs
                    .rivers
                    .iter()
                    .map(|r| r.geometry.clone())
                    .collect::<Vec<_>>(),
            )?,
            height: Box::new(move |p| sampler.height(p, detail_map.at(p))),
            wrap: world.width(),
        })
    }
    /// The ground this map covers: its footprint, or its frame.
    pub fn outline(&self) -> &Geometry {
        &self.outline
    }
    fn contains(&self, p: Point) -> Result<bool, String> {
        self.land
            .as_ref()
            .map_or(Ok(false), |m| m.covers(&point(p)))
    }
    fn dry(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        self.land
            .as_ref()
            .map_or(Ok(None), |m| m.intersection(g))
            .map(|v| v.and_then(polygon))
    }
    fn habitable(&self, p: Point) -> Result<bool, String> {
        if !self.contains(p)? {
            return Ok(false);
        }
        let pos = Position::XY(p);
        for (i, distance) in self.water.distances(
            Bounds(p[0] - 350., p[1] - 350., p[0] + 350., p[1] + 350.),
            pos,
        )? {
            if distance <= self.inputs.rivers[i].bank_radius() {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn workable(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        let Some(land) = self.dry(g)? else {
            return Ok(None);
        };
        let Bounds(w, s, e, n) = self.kernel.bounds(&land)?;
        let mut cutouts = Vec::new();
        for i in self
            .water
            .query(Bounds(w - 350., s - 350., e + 350., n + 350.))?
        {
            let r = &self.inputs.rivers[i];
            if r.bank_radius() > 0. {
                if let Some(channel) = self.kernel.buffer(&r.geometry, r.bank_radius())? {
                    cutouts.push(channel);
                }
            } else {
                cutouts.push(r.geometry.clone());
            }
        }
        if cutouts.is_empty() {
            return Ok(Some(land));
        }
        let Some(excluded) = self.kernel.union_all(&cutouts)? else {
            return Ok(Some(land));
        };
        Ok(self
            .kernel
            .overlay(&land, &excluded, Overlay::Difference)?
            .and_then(polygon))
    }
    fn capture(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        let shape =
            atlas_publication::features::chart::working(g, self.frame, self.wrap, self.kernel)?;
        self.kernel
            .overlay(&shape, &self.outline, Overlay::Intersection)
    }
    fn point_in_chart(&self, mut p: Point) -> Point {
        if let Some(w) = self.wrap {
            p[0] += ((0.5 * (self.frame.0 + self.frame.2) - p[0]) / w).round() * w;
        }
        p
    }
    fn clip_area(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        Ok(self.capture(g)?.and_then(polygon))
    }
    fn reach(&self) -> f64 {
        span(self.frame)
    }
    pub fn scale(&self) -> crate::scale::ScaleContext {
        let area_m2 =
            ((self.frame.2 - self.frame.0).abs() * (self.frame.3 - self.frame.1).abs()).max(1.);
        let spacing_m = (area_m2 / 75_000.).sqrt().max(1.0);
        crate::scale::ScaleContext::from_sampling(
            self.frame,
            spacing_m,
            8,
            matches!(self.detail, Detail::City | Detail::Street),
            self.detail != Detail::World,
        )
    }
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
fn dist(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn offset(p: Point, bearing: f64, distance: f64) -> Point {
    [
        p[0] + distance * bearing.cos(),
        p[1] + distance * bearing.sin(),
    ]
}
fn child(id: Id, key: &str) -> Id {
    Id::v5(id, key.as_bytes())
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
        subject: Default::default(),
    }
}
fn shares(controls: &[f64]) -> Result<(), String> {
    if controls.iter().all(|v| (0.0..=1.).contains(v)) {
        Ok(())
    } else {
        Err("Civilization proportions must be between zero and one".into())
    }
}
#[cfg(test)]
mod tests;
