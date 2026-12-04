//! Ecology: the living landscape and what nature offers on it. Each owner works on the
//! drainage station mesh the crafts and languages use, sampled once by soils into a
//! landscape every later owner shares: where each station stands on its hillslope, how
//! far above its drainage, what was laid there. Soils build the rooting ground on it,
//! biomes the ecological regimes the ground and air admit, biogeography the world's own
//! species, cover the plant and fungal communities and their stands, fauna the wildlife
//! ranges, and resources the natural opportunities and hazards. Values live on stations,
//! so a question at a point is a lookup; outlines are traced only where a map shows them
//! or a later process needs an area.
use crate::{
    chance::Chance,
    elevation::Terrain,
    hydrology::{Mesh, Reshaping},
    spatial::{span, xy, Point},
    stage::ProcessFeature,
};
use atlas_map::{
    regions::{as_geometry, rectangle},
    spatial::{SpatialIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use serde_json::json;

mod bestiary;
mod cover;
mod fauna;
mod habitats;
mod landscape;
mod lineages;
mod resources;
mod signatures;
mod soils;
mod species;
mod stations;
pub use cover::*;
pub use fauna::*;
pub use habitats::*;
pub use landscape::*;
pub use resources::*;
pub use soils::*;
pub use species::*;
pub(crate) use stations::Stations;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    World,
    Region,
    City,
    Street,
    Ground,
}
impl Detail {
    fn metric(self) -> bool {
        matches!(self, Self::Street | Self::Ground)
    }
}
/// The air over a place as ecology reads it: mean temperature and its seasonal swing,
/// annual rain, how far evaporation outruns it, how unevenly it falls through the year,
/// and fog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Atmosphere {
    pub mean_c: f64,
    pub seasonal_range_c: f64,
    pub annual_mm: f64,
    /// Water the air would take from wet ground over a year, in millimetres.
    pub demand_mm: f64,
    /// Nought where rain falls evenly through the year, toward one where it all falls in
    /// one season.
    pub seasonal_contrast: f64,
    pub fog: f64,
}
/// Air at least this warm grows plants.
const GROWING_C: f64 = 5.;
impl Atmosphere {
    pub fn winter_c(&self) -> f64 {
        self.mean_c - self.seasonal_range_c * 0.5
    }
    pub fn summer_c(&self) -> f64 {
        self.mean_c + self.seasonal_range_c * 0.5
    }
    /// The share of the year warm enough to grow in, from a sinusoidal year.
    pub fn growing_season(&self) -> f64 {
        let half = (self.seasonal_range_c * 0.5).max(0.01);
        let x = ((GROWING_C - self.mean_c) / half).clamp(-1., 1.);
        x.acos() / std::f64::consts::PI
    }
    /// Water the ground receives over what the air would take back: rain and fog drip
    /// against demand. Above one the ground stays moist.
    pub fn moisture(&self) -> f64 {
        self.annual_mm * (1. + 0.35 * self.fog.clamp(0., 1.)) / self.demand_mm.max(1.)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SupportKind {
    River,
    Lake,
    Floodplain,
    GlacialTill,
    Alluvium,
    ShoreDeposit,
    Ice,
    Spring,
    Fire,
    Aurora,
    Pressure,
    Greenwood,
    Salt,
    Veil,
    Hallowed,
    Confluence,
    Exclusion,
}
/// A thing earlier processes made that ecology stands on: water, deposits, ice, a
/// craft's landscape, or ground a later process reserved.
#[derive(Clone)]
pub struct Support {
    pub id: Id,
    pub kind: SupportKind,
    pub geometry: Geometry,
    pub width_m: f64,
    pub strength: f64,
    /// The height of a river's or lake's water surface, where known.
    pub level_m: Option<f64>,
    /// Whether a lake is salt.
    pub saline: bool,
    /// The reach a river's water flows on into.
    pub downstream: Option<Id>,
}
impl Support {
    pub fn new(id: Id, kind: SupportKind, geometry: Geometry, width_m: f64, strength: f64) -> Self {
        Self {
            id,
            kind,
            geometry,
            width_m,
            strength,
            level_m: None,
            saline: false,
            downstream: None,
        }
    }
}
/// What every ecology owner of a map works from: the terrain, the earlier products it
/// stands on, and the air.
pub struct Domain<'a> {
    k: &'a dyn SpatialKernel,
    terrain: &'a Terrain,
    detail: Detail,
    lineage: Lineage,
    frame: Bounds,
    outline: Geometry,
    supports: &'a [Support],
    deposits: Vec<&'a Reshaping>,
    climate: &'a dyn Fn(Point) -> Result<Atmosphere, String>,
}
impl<'a> Domain<'a> {
    pub fn new(
        k: &'a dyn SpatialKernel,
        t: &'a Terrain,
        detail: Detail,
        lineage: Lineage,
        supports: &'a [Support],
        climate: &'a dyn Fn(Point) -> Result<Atmosphere, String>,
    ) -> Result<Self, String> {
        let frame = t.frame;
        let outline = t
            .footprint
            .as_ref()
            .map(as_geometry)
            .unwrap_or_else(|| rectangle(frame));
        Ok(Self {
            k,
            terrain: t,
            detail,
            lineage,
            frame,
            outline,
            supports,
            deposits: vec![],
            climate,
        })
    }
    /// What water and ice laid on the ground, read station by station.
    pub fn with_deposits(mut self, fields: Vec<&'a Reshaping>) -> Self {
        self.deposits = fields;
        self
    }
    /// Metres between terrain samples on this map.
    fn fidelity(&self) -> f64 {
        self.terrain
            .sampling_metres
            .unwrap_or(span(self.frame) * 0.002)
            .max(0.1)
    }
    fn id(&self, role: &str, i: usize) -> Id {
        self.lineage.own(role, &i.to_string())
    }
    /// The seed that lays this map's ecological stations: the map's own, so rerolling
    /// one owner never moves the ground the others stand on.
    fn station_seed(&self) -> u64 {
        id_seed(self.lineage.own("ecological stations", "0"))
    }
    fn supports(&self, kinds: &[SupportKind]) -> impl Iterator<Item = &Support> {
        let kinds = kinds.to_vec();
        self.supports
            .iter()
            .filter(move |s| kinds.contains(&s.kind) && s.strength > 0.)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch<T> {
    pub id: Id,
    pub source: Option<Id>,
    pub geometry: Geometry,
    pub value: T,
    pub scale_m: f64,
    pub seed: u64,
    pub pinned: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Zone<T> {
    pub id: Id,
    pub geometry: Geometry,
    pub kind: T,
}
/// Areas found by a point: the latest pinned area wins, else the latest.
pub struct PatchQuery<'a, T> {
    patches: &'a [Patch<T>],
    index: Box<dyn SpatialIndex + 'a>,
}
impl<'a, T> PatchQuery<'a, T> {
    fn new(k: &'a dyn SpatialKernel, patches: &'a [Patch<T>]) -> Result<Self, String> {
        let shapes: Vec<_> = patches.iter().map(|s| s.geometry.clone()).collect();
        Ok(Self {
            patches,
            index: k.index(&shapes)?,
        })
    }
    fn patch(&self, p: Point) -> Result<Option<&'a Patch<T>>, String> {
        let [x, y] = p;
        let matches = self.index.distances(Bounds(x, y, x, y), Position::XY(p))?;
        Ok(matches
            .into_iter()
            .filter(|(_, dist)| *dist == 0.)
            .max_by_key(|(i, _)| (self.patches[*i].pinned, *i))
            .map(|(i, _)| &self.patches[i]))
    }
}
/// Authored areas found by a point, the latest first.
struct Zones<'a, T> {
    zones: &'a [Zone<T>],
    index: Box<dyn SpatialIndex + 'a>,
}
impl<'a, T: Copy> Zones<'a, T> {
    fn new(k: &'a dyn SpatialKernel, zones: &'a [Zone<T>]) -> Result<Self, String> {
        let shapes: Vec<_> = zones.iter().map(|z| z.geometry.clone()).collect();
        Ok(Self {
            zones,
            index: k.index(&shapes)?,
        })
    }
    fn at(&self, p: Point) -> Result<Option<&'a Zone<T>>, String> {
        if self.zones.is_empty() {
            return Ok(None);
        }
        let [x, y] = p;
        Ok(self
            .index
            .distances(Bounds(x, y, x, y), Position::XY(p))?
            .into_iter()
            .filter(|(_, d)| *d == 0.)
            .map(|(i, _)| i)
            .max()
            .map(|i| &self.zones[i]))
    }
}
fn finite_controls(values: &[f64]) -> Result<(), String> {
    if values.iter().all(|v| (0.0..=1.).contains(v)) {
        Ok(())
    } else {
        Err("Ecology controls must be between zero and one".into())
    }
}
fn perturb(seed: u64, p: Point, scale: f64) -> f64 {
    crate::chance::sampled_band(seed, p, scale.max(1.), 0.)
}
fn feature<T: Serialize>(p: &Patch<T>, layer: &'static str, kind: &str) -> ProcessFeature {
    ProcessFeature {
        id: p.id,
        layer,
        kind: kind.into(),
        geometry: p.geometry.clone(),
        attributes: json!({"source":p.source,"character":p.value,"scaleMetres":p.scale_m,"pinned":p.pinned}),
    }
}
fn class_name<T: Serialize>(kind: T) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default()
}
fn id_seed(id: Id) -> u64 {
    u64::from_le_bytes(id.to_bytes()[..8].try_into().unwrap())
}
