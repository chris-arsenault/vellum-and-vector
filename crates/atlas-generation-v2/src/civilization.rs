//! Inhabited places, working land, affiliations and the connections between them.
use crate::geography::Upstream;
use crate::{
    chance::Chance,
    elevation::Terrain,
    spatial::{at, span, xy, Point},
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
mod journeys;
mod livelihood;
mod places;
mod settlements;
mod works;
pub use affiliation::*;
pub use journeys::*;
pub use livelihood::*;
pub use places::*;
pub use settlements::*;
pub use works::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    World,
    Region,
    City,
    Street,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Ground {
    pub fertility: f64,
    pub woodland: f64,
    pub hazard: f64,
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
    Fertile,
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
    pub sample: &'a dyn Fn(Point) -> Result<Ground, String>,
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
    evidence: Box<dyn SpatialIndex + 'a>,
    height: Box<dyn Fn(Point) -> Result<f64, String> + 'a>,
    shore: Box<dyn Fn(Point) -> Result<f64, String> + 'a>,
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
        let coasts = terrain.continents.index_for(k, world, frame)?;
        let sampler = terrain.evaluator(k)?;
        let fidelity = terrain.sampling_metres.unwrap_or(100.);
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
            evidence: k.index(
                &inputs
                    .opportunities
                    .iter()
                    .map(|r| r.geometry.clone())
                    .collect::<Vec<_>>(),
            )?,
            height: Box::new(move |p| sampler.height(p, fidelity)),
            shore: Box::new(move |p| coasts.distance(p)),
            wrap: world.width(),
        })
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
        let Some(mut land) = self.dry(g)? else {
            return Ok(None);
        };
        let Bounds(w, s, e, n) = self.kernel.bounds(&land)?;
        for i in self
            .water
            .query(Bounds(w - 350., s - 350., e + 350., n + 350.))?
        {
            let r = &self.inputs.rivers[i];
            let buffered;
            let channel = if r.bank_radius() > 0. {
                buffered = self.kernel.buffer(&r.geometry, r.bank_radius())?;
                let Some(channel) = &buffered else { continue };
                channel
            } else {
                &r.geometry
            };
            let Some(part) = self
                .kernel
                .overlay(&land, channel, Overlay::Difference)?
                .and_then(polygon)
            else {
                return Ok(None);
            };
            land = part;
        }
        Ok(Some(land))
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
    fn near(&self, p: Point, r: f64) -> Result<Vec<(&Opportunity, f64)>, String> {
        Ok(self
            .evidence
            .distances(
                Bounds(p[0] - r, p[1] - r, p[0] + r, p[1] + r),
                Position::XY(p),
            )?
            .into_iter()
            .filter(|(_, d)| *d <= r)
            .map(|(i, d)| (&self.inputs.opportunities[i], d))
            .collect())
    }
    fn water_distance(&self, p: Point) -> Result<f64, String> {
        Ok(self
            .water
            .nearest_with_distance(Position::XY(p))?
            .map_or(f64::INFINITY, |(_, d)| d))
    }
    fn clip_area(&self, g: &Geometry) -> Result<Option<Geometry>, String> {
        Ok(self.capture(g)?.and_then(polygon))
    }
    fn id(&self, kind: &str, i: usize) -> Id {
        self.lineage
            .made(kind.as_bytes(), &(i as u64).to_le_bytes())
    }
    fn reach(&self) -> f64 {
        span(self.frame)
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
fn midpoint(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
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
    }
}
fn shares(controls: &[f64]) -> Result<(), String> {
    if controls.iter().all(|v| (0.0..=1.).contains(v)) {
        Ok(())
    } else {
        Err("Civilization proportions must be between zero and one".into())
    }
}
fn ordered(scores: &[f64], direction: atlas_hpc::Direction) -> Result<Vec<usize>, String> {
    atlas_hpc::radix_order(&[atlas_hpc::NumericKey::Float(scores)], direction)
        .map_err(str::to_owned)
}
fn choose_piece(d: &Domain<'_>, g: Geometry, p: Point) -> Result<Option<Geometry>, String> {
    if let Geometry::MultiPolygon { coordinates } = g {
        for rings in coordinates {
            let piece = Geometry::Polygon { coordinates: rings };
            if d.kernel.relation(&piece, &point(p), Predicate::Covers)? {
                return Ok(Some(piece));
            }
        }
        Ok(None)
    } else {
        Ok(Some(g))
    }
}
#[cfg(test)]
mod tests;
