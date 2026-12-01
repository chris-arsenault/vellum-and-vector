//! Medium-specific landscapes on accepted source records, ice, drainage and atmospheric circulation.
use crate::{
    climate::{Moisture, Ocean, Thermal, Wind},
    elevation::Terrain,
    hydrology::{IceGeography, WaterNetwork},
    magic_foundations::{MagicSources, Source},
    spatial::Point,
    stage::ProcessFeature,
};
use atlas_map::{
    spatial::{Overlay, Predicate, SpatialKernel},
    Geometry, Id, Position,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod construction;
mod effects;
mod interference;
mod media;
#[cfg(test)]
mod tests;
pub use effects::{GroundAlteration, RockSurface, SurfaceRock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Domain {
    Fire,
    Aurora,
    Pressure,
    Greenwood,
    Salt,
    Veil,
    Hallowed,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DomainControl {
    pub enabled: bool,
    pub strength: f64,
    pub extent: f64,
}
impl Default for DomainControl {
    fn default() -> Self {
        Self {
            enabled: true,
            strength: 1.,
            extent: 1.,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: Id,
    pub domain: Domain,
    pub near: Point,
    pub within_m: f64,
    pub required: bool,
    pub reaction: Option<Reaction>,
    pub paired_door: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PracticeKind {
    MaintainedBoundary,
    DeathSite,
    AncientGrove,
    Peat,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Practice {
    pub id: Id,
    pub evidence: Id,
    pub kind: PracticeKind,
    pub geometry: Geometry,
    pub reach_m: f64,
    pub strength: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ManifestationControls {
    pub domains: BTreeMap<Domain, DomainControl>,
    pub permit_changes: bool,
    pub protected: Vec<Geometry>,
    pub requests: Vec<Request>,
    pub practices: Vec<Practice>,
}
impl Default for ManifestationControls {
    fn default() -> Self {
        use Domain::*;
        Self {
            domains: [Fire, Aurora, Pressure, Greenwood, Salt, Veil, Hallowed]
                .into_iter()
                .map(|d| (d, DomainControl::default()))
                .collect(),
            permit_changes: false,
            protected: vec![],
            requests: vec![],
            practices: vec![],
        }
    }
}
impl ManifestationControls {
    fn control(&self, d: Domain) -> DomainControl {
        self.domains.get(&d).copied().unwrap_or_default()
    }
    fn validate(&self) -> Result<(), String> {
        if self.domains.values().any(|c| {
            !c.strength.is_finite() || !c.extent.is_finite() || c.extent <= 0. || c.strength < 0.
        }) {
            return Err("Influence extent must be positive and strength nonnegative".into());
        }
        for r in &self.requests {
            if r.id == Id::NIL
                || !r.within_m.is_finite()
                || r.within_m < 0.
                || !r.near.iter().all(|v| v.is_finite())
            {
                return Err(
                    "A magical landscape request needs an identity and finite search area".into(),
                );
            }
        }
        Ok(())
    }
}

pub struct Inputs<'a> {
    pub terrain: &'a Terrain,
    pub sources: &'a MagicSources,
    pub water: &'a WaterNetwork,
    pub ice: &'a IceGeography,
    pub thermal: &'a Thermal,
    pub moisture: &'a Moisture,
    pub wind: &'a Wind,
    pub ocean: &'a Ocean,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Landscape {
    ActiveVein,
    SpentVein,
    FallenDebris,
    WarmRiver,
    CoreGravel,
    ChargedIce,
    RelictColdValley,
    ThawStrip,
    DeepRay,
    CrushShore,
    ShelteredWake,
    StormTrack,
    Springwood,
    OasisChain,
    Peatwood,
    GlassFlat,
    SaltPan,
    BrineDust,
    BarrowHeath,
    Door,
    WildZone,
    WardInterior,
    WardRim,
}
impl Landscape {
    pub fn domain(self) -> Domain {
        use Landscape::*;
        match self {
            ActiveVein | SpentVein | FallenDebris | WarmRiver | CoreGravel => Domain::Fire,
            ChargedIce | RelictColdValley | ThawStrip => Domain::Aurora,
            DeepRay | CrushShore | ShelteredWake | StormTrack => Domain::Pressure,
            Springwood | OasisChain | Peatwood => Domain::Greenwood,
            GlassFlat | SaltPan | BrineDust | BarrowHeath => Domain::Salt,
            Door | WildZone => Domain::Veil,
            WardInterior | WardRim => Domain::Hallowed,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Influence {
    pub id: Id,
    pub source: Id,
    pub carrier: Id,
    pub domain: Domain,
    pub kind: Landscape,
    pub geometry: Geometry,
    pub strength: f64,
    pub reach_m: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reaction {
    CrackedRim,
    SteamShore,
    ScaldedSpring,
    BurntClean,
    BreachedCoast,
    FrozenForest,
    PreservedDead,
    SaltedSpring,
    FogSabkha,
    DyingTrees,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Meeting {
    pub id: Id,
    pub first: Id,
    pub second: Id,
    pub reaction: Reaction,
    pub geometry: Geometry,
    pub strength: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tear {
    pub id: Id,
    pub meeting: Id,
    pub point: Point,
    pub partner: Option<Id>,
    pub alternate: Option<Geometry>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PhysicalEffect {
    Hardening,
    SteamFractures,
    ShoreScour { depth_m: f64 },
    RootedBanks,
    BrineCrust,
    PreserveIce { fraction: f64 },
    WarmReach { delta_c: f64 },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LandChange {
    pub cause: Id,
    pub target: Option<Id>,
    pub geometry: Geometry,
    pub effect: PhysicalEffect,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Manifestations {
    #[serde(default)]
    scope: Option<Scope>,
    pub supports: Vec<Influence>,
    pub meetings: Vec<Meeting>,
    pub tears: Vec<Tear>,
    pub bindings: Vec<Source>,
    pub amendments: Vec<LandChange>,
    #[serde(default)]
    pub earthworks: Vec<crate::hydrology::Amendment>,
    pub notices: BTreeMap<Id, String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Scope {
    outline: Geometry,
    bounds: atlas_map::Bounds,
    wrap: Option<f64>,
    seed: u64,
}
fn key(parent: Id, kind: impl std::fmt::Debug, carrier: Id) -> Id {
    Id::v5(parent, format!("{kind:?}/{carrier}").as_bytes())
}
fn point(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}
fn area(k: &dyn SpatialKernel, g: &Geometry, r: f64) -> Result<Option<Geometry>, String> {
    k.buffer(g, r.max(0.))
        .map(|s| s.and_then(atlas_map::regions::polygon))
}
fn overlay(
    k: &dyn SpatialKernel,
    a: &Geometry,
    b: &Geometry,
    op: Overlay,
) -> Result<Option<Geometry>, String> {
    k.overlay(a, b, op)
        .map(|s| s.and_then(atlas_map::regions::polygon))
}
fn center(k: &dyn SpatialKernel, g: &Geometry) -> Result<Point, String> {
    k.interior_position(g).map(crate::spatial::xy)
}
impl Manifestations {
    /// Read a late binding in place of the same latent origin; new evidenced practices
    /// extend the source inventory without removing off-map or unbound early sources.
    pub fn effective_sources(&self, early: &MagicSources) -> MagicSources {
        let mut effective = early.clone();
        for binding in &self.bindings {
            if let Some(slot) = effective.records.iter_mut().find(|s| s.id == binding.id) {
                *slot = binding.clone();
            } else {
                effective.records.push(binding.clone());
            }
        }
        effective
    }
    pub fn query<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<Influences<'a>, String> {
        let mut index = atlas_map::spatial::BoundsIndex::default();
        for s in &self.supports {
            index.push(k.bounds(&s.geometry)?);
        }
        Ok(Influences {
            k,
            product: self,
            index,
        })
    }
    pub fn generate(
        k: &dyn SpatialKernel,
        i: &Inputs<'_>,
        seed: u64,
        c: &ManifestationControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        c.validate()?;
        construction::generate(k, i, seed, c, parent)
    }
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut result:Vec<_>=self.supports.iter().map(|s|ProcessFeature{
            id:s.id,layer:"magic",kind:serde_json::json!(s.kind).as_str().unwrap_or("influence").into(),geometry:s.geometry.clone(),
            attributes:serde_json::json!({"system":s.domain,"source":s.source,"carrier":s.carrier,"strength":s.strength,"reachMetres":s.reach_m,
                "tear":self.tears.iter().find(|t|t.id==s.id)}),
        }).collect();
        result.extend(self.meetings.iter().map(|m|ProcessFeature{id:m.id,layer:"magic",
            kind:serde_json::json!(m.reaction).as_str().unwrap_or("confluence").into(),geometry:m.geometry.clone(),
            attributes:serde_json::json!({"first":m.first,"second":m.second,"strength":m.strength,"confluence":true})}));
        result
    }
}

pub struct Influences<'a> {
    k: &'a dyn SpatialKernel,
    product: &'a Manifestations,
    index: atlas_map::spatial::BoundsIndex,
}
impl<'a> Influences<'a> {
    pub fn at(&self, p: Point, domain: Domain) -> Result<Option<&'a Influence>, String> {
        let here = point(p);
        let mut found: Option<&Influence> = None;
        for idx in self.index.query(atlas_map::Bounds(p[0], p[1], p[0], p[1])) {
            let s = &self.product.supports[idx];
            if s.domain == domain
                && self.k.relation(&s.geometry, &here, Predicate::Covers)?
                && found.is_none_or(|a| s.strength > a.strength)
            {
                found = Some(s);
            }
        }
        Ok(found)
    }
}
