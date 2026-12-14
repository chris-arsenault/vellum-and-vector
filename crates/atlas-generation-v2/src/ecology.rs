//! Ecology: the living landscape and what nature offers on it. Every owner works on the
//! map's places (regions.rs): its natural regions — the land divided at rock contacts,
//! landform bodies and climate lines — the links between them, and the bodies earlier
//! processes placed within and across them (river plains, lakes, salt pans, volcanoes,
//! craft landscapes, the sea). Each place carries what it holds, the earlier products
//! integrated over its shape. Soils give each place a catena and lay loess sheets,
//! biomes give each place a regime, biogeography founds lineages across the places'
//! links, cover stands on each place and dates the great scars, fauna feeds each place's
//! animals and sets the lairs, and resources record what each place offers and
//! threatens. A question at a point finds the place holding it. Ecology keeps no lattice
//! of its own.
use crate::{
    chance::Chance, detail::DetailMap, elevation::Terrain, hydrology::Reshaping, spatial::Point,
    stage::ProcessFeature,
};
use atlas_catalogue::Closed;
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
mod danger;
mod deposits;
mod fauna;
mod fauna_family;
mod habitats;
mod lineages;
mod regions;
mod resources;
mod signatures;
mod soils;
mod species;
mod stands;
pub use bestiary::{
    BestiarySpecies, BestiarySpeciesFacts, Creature, CreatureFacts, Need, Rarity, BESTIARY_SPECIES,
    CREATURES,
};
pub use cover::*;
pub use danger::{Danger, Dangerous};
pub use deposits::{
    DepositDomain, DepositForm, DepositFormFacts, DepositSetting, DEPOSIT_FORMS,
};
pub use fauna::*;
pub use fauna_family::{FaunaDomain, FaunaForm, FaunaFormFacts, FaunaSetting, FAUNA_FORMS};
pub use habitats::*;
pub use regions::{
    Body, BodyKind, Character, Conditions, Edge, Level, Link, NaturalRegion, NaturalRegions, Place,
    Places, RegionControls, Relief, Warmth, Wetness, POSITIONS,
};
pub use resources::*;
pub use soils::*;
pub use species::*;
pub use stands::{StandDomain, StandForm, StandFormFacts, StandSetting, STAND_FORMS};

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
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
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
impl SupportKind {
    /// The deposit a support of this kind lays on the ground it covers.
    pub fn laid(self) -> Option<atlas_materials::Deposit> {
        use atlas_materials::Deposit;
        match self {
            Self::Floodplain | Self::Alluvium => Some(Deposit::Alluvium),
            Self::GlacialTill => Some(Deposit::Till),
            Self::ShoreDeposit => Some(Deposit::Shore),
            _ => None,
        }
    }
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
    detail_map: DetailMap,
    detail: Detail,
    lineage: Lineage,
    frame: Bounds,
    outline: Geometry,
    supports: &'a [Support],
    deposits: Vec<&'a Reshaping>,
    presences: std::rc::Rc<crate::resolution::Presences>,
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
        let detail_map = t.detail();
        Ok(Self {
            k,
            terrain: t,
            detail_map,
            detail,
            lineage,
            frame,
            outline,
            supports,
            deposits: vec![],
            presences: Default::default(),
            climate,
        })
    }
    /// What water and ice laid on the ground, read station by station.
    pub fn with_deposits(mut self, fields: Vec<&'a Reshaping>) -> Self {
        self.deposits = fields;
        self
    }
    /// Multiscale occupied bodies and environmental media (`Heat`, `Spray`) from earlier families.
    pub fn with_presences(mut self, presences: std::rc::Rc<crate::resolution::Presences>) -> Self {
        self.presences = presences;
        self
    }
    /// Metres between base terrain samples on this map.
    fn fidelity(&self) -> f64 {
        self.terrain.reading_m()
    }
    pub(crate) fn scale(&self) -> crate::scale::ScaleContext {
        let spacing_m = self.fidelity();
        let adaptive = self.terrain.adaptive_multiplier.unwrap_or(1).max(1);
        let local_metric = matches!(self.detail, Detail::City | Detail::Street | Detail::Ground);
        let regional = self.detail != Detail::World;
        crate::scale::ScaleContext::from_sampling(
            self.frame,
            spacing_m,
            adaptive,
            local_metric,
            regional,
        )
    }
    pub(crate) fn detail_map(&self) -> &DetailMap {
        &self.detail_map
    }
    pub(crate) fn edge<'b>(&'b self, seed: u64, purpose: &'b str) -> crate::forming::Edge<'b> {
        crate::forming::Edge::of_detail(seed, purpose, &self.detail_map)
    }
    pub(crate) fn field_tracer(&self) -> Result<crate::forming::FieldTracer<'_>, String> {
        let wrap = self
            .terrain
            .coordinates()
            .width()
            .filter(|_| self.detail == Detail::World);
        crate::forming::FieldTracer::over(
            self.k,
            self.frame,
            &self.outline,
            wrap,
            &self.detail_map,
            self.station_seed(),
        )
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
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    pub source: Option<Id>,
    #[serde(with = "crate::store::compact_geometry")]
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
        Ok(self
            .index
            .covering(Position::XY(p))?
            .into_iter()
            .max_by_key(|&i| (self.patches[i].pinned, i))
            .map(|i| &self.patches[i]))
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
        Ok(self
            .index
            .covering(Position::XY(p))?
            .into_iter()
            .max()
            .map(|i| &self.zones[i]))
    }
}
/// Items joined into groups, each group known by its least member: places that meet and
/// share something, joined across their links.
pub(crate) struct Joins(Vec<usize>);
impl Joins {
    pub fn new(n: usize) -> Self {
        Self((0..n).collect())
    }
    pub fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    pub fn join(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.root(a), self.root(b));
        self.0[ra.max(rb)] = ra.min(rb);
    }
    /// The groups of the items `keep` admits, each its members in order.
    pub fn groups(&mut self, keep: impl Fn(usize) -> bool) -> Vec<Vec<usize>> {
        let mut out = std::collections::BTreeMap::<usize, Vec<usize>>::new();
        for i in (0..self.0.len()).filter(|&i| keep(i)) {
            out.entry(self.root(i)).or_default().push(i);
        }
        out.into_values().collect()
    }
}
/// How much the world's noise speeds and slows a feature growing over its ground, over
/// swells of the feature's own breadth.
const CORE_PACE: f64 = 0.4;
/// The edge warp's pull and broadest swell, in working mesh steps.
const CORE_WARP: (f64, f64) = (1.5, 6.);

/// The heart of a feature held over natural regions — a herd's range, dangerous country:
/// grown (`crate::forming`) inside `ground`, the held regions joined, from the region of
/// greatest `weight`, over each region as readily as its weight stands to the greatest,
/// until it covers the regions' ground each counted by that share. So a feature strong
/// over all its regions fills them, and one strong in a few fills those and thins out
/// across the rest, its edge shaped by the world's noise rather than drawn along the
/// regions' edges. None where no region has any weight.
pub fn heart(
    d: &Domain<'_>,
    natural: &NaturalRegions,
    ground: &Geometry,
    held: &[usize],
    weight: &dyn Fn(usize) -> f64,
    cause: Id,
) -> Result<Option<Geometry>, String> {
    use crate::forming::{form, Extent, Ground, Seed, Style, Swell};
    let k = d.k;
    let Some(&best) = held
        .iter()
        .max_by(|&&a, &&b| weight(a).total_cmp(&weight(b)).then(b.cmp(&a)))
    else {
        return Ok(None);
    };
    let most = weight(best);
    if most <= 0. {
        return Ok(None);
    }
    let regions = &natural.regions;
    let km2: f64 = held
        .iter()
        .map(|&n| (weight(n) / most).clamp(0., 1.) * regions[n].area_km2)
        .sum();
    let shapes: Vec<Geometry> = held.iter().map(|&n| regions[n].geometry.clone()).collect();
    let index = k.index(&shapes)?;
    let sample = |p: Point| -> Result<f64, String> {
        Ok(index
            .covering(Position::XY(p))?
            .into_iter()
            .map(|i| (weight(held[i]) / most).clamp(0., 1.))
            .fold(0., f64::max))
    };
    let favour = |w: &f64| *w;
    let toll = |_: &f64, _: &f64| 0.;
    let mesh_m = d.fidelity();
    let places = form(
        k,
        &Ground {
            area: ground,
            parts: &[],
        },
        &Style {
            purpose: "the heart of a feature",
            seed: id_seed(cause),
            mesh_m,
            detail: Some(d.detail_map()),
            sample: &sample,
            favour: &favour,
            toll: &toll,
            drag: None,
            seeds: vec![Seed {
                at: crate::spatial::xy(k.interior_position(&regions[best].geometry)?),
                cause: Some(cause),
                km2,
                reach_m: f64::INFINITY,
            }],
            scattered: None,
            extent: Extent::Budget,
            pace: Swell {
                strength: CORE_PACE,
                scale_m: (km2 * 1e6).sqrt(),
            },
            warp: Swell {
                strength: CORE_WARP.0 * mesh_m,
                scale_m: CORE_WARP.1 * mesh_m,
            },
        },
    )?;
    Ok(places.into_iter().next().map(|p| p.geometry))
}
/// The union of `shapes`, none where there are none.
fn union(k: &dyn SpatialKernel, shapes: &[Geometry]) -> Result<Option<Geometry>, String> {
    if shapes.is_empty() {
        return Ok(None);
    }
    k.union_all(shapes)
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
        subject: Default::default(),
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
