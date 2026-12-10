//! The language families of a world before any people are placed on it, built off the
//! station lattice via [`crate::forming`].
//!
//! - **Old layer of families:** about one per `LAND_PER_FAMILY_M2 / diversity` of land,
//!   seeded on livable ground (mild, watered, low, near rivers), grown by `forming::form`
//!   (`Extent::Partition`) over land and sea (fast along rivers, slowed by height/drought/
//!   cold/sea) and clipped to landmasses.
//! - **Expansions:** `controls.expansions` budgeted fronts (`Extent::Budget`) with higher
//!   terrain contrast (`EXPANSION_CONTRAST`), subtracting overrun ground from older
//!   families and absorbing tiny slivers `< SPEECH_KM2`, leaving sheltered relict pockets.
//! - **Branches (dialects):** partitioned per connected surviving polygon component of each
//!   family, recording `BranchCause` and a deterministic 1-step [`VoiceDrift`].
//! - **Spatial lookup:** [`LanguageLookup`] answers `at`, `first_at`, and `branch_at` via
//!   `atlas-map`'s `SpatialIndex` (with cylindrical wrap and nearest-shore sea fallback).
use crate::{
    chance::{order, ticket, Chance},
    forming::{self, Extent, Ground as FormGround, Seed, Style, Swell},
    hydrology::{Site, WaterNetwork},
    spatial::{xy, Point},
};
use atlas_map::{
    regions::parts as poly_parts,
    spatial::{Overlay, SpatialIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
mod branches;
mod history;
#[cfg(test)]
mod tests;

/// The five atlas naming base voices.
pub const VOICES: [&str; 5] = ["marches", "costa", "fjords", "wadis", "isles"];
/// Square metres of land a family's homeland stands for, before the diversity control,
/// and how near another homeland may lie, as a share of the side of that much land.
const LAND_PER_FAMILY_M2: f64 = 7.0e11;
const HOMELAND_SPACING: f64 = 0.6;
/// Pace along rivers, across sea, and highland/arid thresholds.
pub(super) const ALONG_RIVERS: f64 = 2.4;
pub(super) const ACROSS_SEA: f64 = 0.25;
pub(super) const HIGH_GROUND_M: f64 = 1_200.;
pub(super) const DRY_RAIN_MM: f64 = 250.;
/// Livable homeland climate & elevation parameters.
const MILD_C: f64 = 15.;
const MILD_SPAN_C: f64 = 10.;
const WATERED_MM: f64 = 800.;
const LOW_M: f64 = 800.;
const BY_RIVER: f64 = 1.5;
const EXPANSIONS: u32 = 2;
/// World-fixed `forming` pace and edge-warp swells for language boundaries.
pub(super) const LANG_PACE_STRENGTH: f64 = 0.30;
pub(super) const LANG_PACE_SCALE_M: f64 = 350_000.;
pub(super) const LANG_WARP_STRENGTH_M: f64 = 22_000.;
pub(super) const LANG_WARP_SCALE_M: f64 = 250_000.;
/// Minimum working mesh spacing on continental maps to keep `forming` fast while resolving
/// `SPEECH_KM2` pockets cleanly.
pub(super) const LANG_WORLD_MESH_FLOOR_M: f64 = 20_000.;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LanguageControls {
    pub diversity: f64,
    pub expansions: u32,
}
impl Default for LanguageControls {
    fn default() -> Self {
        Self {
            diversity: 1.,
            expansions: EXPANSIONS,
        }
    }
}

/// Curated 1-step orthographic/phonological shift applied to inherited roots/endings in
/// `atlas-names`. Max depth 1 (never chained) so sister dialects sound related and legible.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VoiceDrift {
    Lenition,
    Fortition,
    VowelRaise,
    VowelOpen,
    Palatalize,
    Apocope,
}
impl VoiceDrift {
    pub const ALL: [Self; 6] = [
        Self::Lenition,
        Self::Fortition,
        Self::VowelRaise,
        Self::VowelOpen,
        Self::Palatalize,
        Self::Apocope,
    ];
    pub fn from_branch(id: Id, cause: &BranchCause) -> Option<Self> {
        if matches!(cause, BranchCause::Core) {
            return None;
        }
        let idx = ((id.0 ^ (id.0 >> 64)) as usize) % Self::ALL.len();
        Some(Self::ALL[idx])
    }
}

/// Structured linguistic voice: proto-family base profile + seed, optional 1-step branch
/// drift, weighted blend shares for creole/contact hubs, and substrate voice for layered
/// conquered/ancient places.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    pub culture: String,
    pub seed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<VoiceDrift>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blend: Vec<(String, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub substrate: Option<String>,
}
impl Voice {
    pub fn simple(culture: impl Into<String>, seed: u64) -> Self {
        Self {
            culture: culture.into(),
            seed,
            drift: None,
            blend: vec![],
            substrate: None,
        }
    }
    pub fn drifted(&self, id: Id, cause: &BranchCause) -> Self {
        Self {
            culture: self.culture.clone(),
            seed: (id.0 >> 64) as u64,
            drift: VoiceDrift::from_branch(id, cause),
            blend: vec![],
            substrate: self.substrate.clone(),
        }
    }
    pub fn blended(shares: Vec<(String, f64)>, seed: u64) -> Self {
        let primary = shares
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or_else(|| VOICES[0].to_owned(), |(c, _)| c.clone());
        Self {
            culture: primary,
            seed,
            drift: None,
            blend: shares,
            substrate: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Family {
    pub id: Id,
    pub homeland: Point,
    pub voice: Voice,
    pub homeground: Homeground,
    pub expansion: Option<Expansion>,
    pub kept: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Homeground {
    pub temperature_c: f64,
    pub rainfall_mm: f64,
    pub height_m: f64,
    pub river: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Expansion {
    pub order: u32,
    pub years_ago: f64,
    pub reach_m: f64,
    pub overran: Vec<Overrun>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Overrun {
    pub family: Id,
    pub share: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub id: Id,
    pub family: u16,
    pub centre: Point,
    pub voice: Voice,
    pub cause: BranchCause,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BranchCause {
    Core,
    Frontier { over: Option<Id> },
    AcrossSea,
    Range { height_m: f64 },
    Relict { refuge: Refuge },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Refuge {
    Highland,
    Desert,
    Cold,
    Island,
    Holdout,
}

/// Polygonal ground held by one family (current or oldest layer).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyExtent {
    pub family: u16,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub area_km2: f64,
}

/// Polygonal ground held by one dialect branch.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchExtent {
    pub branch: u16,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub area_km2: f64,
}

/// Off-lattice inputs for [`LanguageFamilies::spread`].
pub struct LanguageInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub wrap: Option<f64>,
    pub outline: &'a Geometry,
    pub land: Option<&'a Geometry>,
    pub detail: Option<&'a crate::detail::DetailMap>,
    pub lineage: Lineage,
    pub seed: u64,
    pub sample: &'a dyn Fn(Point) -> Result<Site, String>,
    pub water: &'a WaterNetwork,
}

/// The language families of a world, their branches, and their exact polygon extents.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanguageFamilies {
    pub families: Vec<Family>,
    pub branches: Vec<Branch>,
    pub wanted: u32,
    #[serde(default)]
    pub frame: Option<Bounds>,
    #[serde(default)]
    pub wrap: Option<f64>,
    #[serde(default)]
    pub current_extents: Vec<FamilyExtent>,
    #[serde(default)]
    pub oldest_extents: Vec<FamilyExtent>,
    #[serde(default)]
    pub branch_extents: Vec<BranchExtent>,
}

/// Prepared `SpatialIndex`-backed lookup over [`LanguageFamilies`] extents with
/// cylindrical wrap normalization and nearest-shore sea fallback.
pub struct LanguageLookup<'a> {
    families: &'a LanguageFamilies,
    current: Option<Box<dyn SpatialIndex + 'a>>,
    oldest: Option<Box<dyn SpatialIndex + 'a>>,
    branches: Option<Box<dyn SpatialIndex + 'a>>,
}

impl<'a> LanguageLookup<'a> {
    pub fn new(k: &'a dyn SpatialKernel, families: &'a LanguageFamilies) -> Result<Self, String> {
        let idx = |geoms: Vec<Geometry>| -> Result<Option<Box<dyn SpatialIndex + 'a>>, String> {
            if geoms.is_empty() {
                Ok(None)
            } else {
                Ok(Some(k.index(&geoms)?))
            }
        };
        let cur: Vec<Geometry> = families
            .current_extents
            .iter()
            .map(|e| e.geometry.clone())
            .collect();
        let old: Vec<Geometry> = families
            .oldest_extents
            .iter()
            .map(|e| e.geometry.clone())
            .collect();
        let br: Vec<Geometry> = families
            .branch_extents
            .iter()
            .map(|e| e.geometry.clone())
            .collect();
        Ok(Self {
            families,
            current: idx(cur)?,
            oldest: idx(old)?,
            branches: idx(br)?,
        })
    }

    fn norm(&self, mut p: Point) -> Point {
        if let (Some(w), Some(frame)) =
            (self.families.wrap.filter(|&w| w > 0.), self.families.frame)
        {
            let x0 = frame.0;
            p[0] = x0 + (p[0] - x0).rem_euclid(w);
        }
        p
    }

    fn pick(index: Option<&(dyn SpatialIndex + 'a)>, p: Point) -> Option<usize> {
        let ix = index?;
        let pos = Position::XY(p);
        if let Ok(hits) = ix.covering(pos) {
            if let Some(i) = hits.into_iter().next() {
                return Some(i);
            }
        }
        ix.nearest_with_distance(pos).ok().flatten().map(|(i, _)| i)
    }

    pub fn at(&self, p: Point) -> Option<&'a Family> {
        let i = Self::pick(self.current.as_deref(), self.norm(p))?;
        self.families
            .families
            .get(self.families.current_extents[i].family as usize)
    }

    pub fn first_at(&self, p: Point) -> Option<&'a Family> {
        let i = Self::pick(self.oldest.as_deref(), self.norm(p))?;
        self.families
            .families
            .get(self.families.oldest_extents[i].family as usize)
    }

    pub fn branch_at(&self, p: Point) -> Option<&'a Branch> {
        let i = Self::pick(self.branches.as_deref(), self.norm(p))?;
        self.families
            .branches
            .get(self.families.branch_extents[i].branch as usize)
    }
}

impl LanguageFamilies {
    pub fn lookup<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<LanguageLookup<'a>, String> {
        LanguageLookup::new(k, self)
    }

    /// Polygonal regions where an expansion overran an older family (`oldest != current`):
    /// returns `(overrun_family_idx, expander_family_idx, geometry)`.
    pub fn overrun_areas(
        &self,
        k: &dyn SpatialKernel,
    ) -> Result<Vec<(u16, u16, Geometry)>, String> {
        let mut out = vec![];
        for old in &self.oldest_extents {
            let ob = k.bounds(&old.geometry)?;
            for cur in &self.current_extents {
                if cur.family == old.family {
                    continue;
                }
                let cb = k.bounds(&cur.geometry)?;
                if ob.2 < cb.0 || cb.2 < ob.0 || ob.3 < cb.1 || cb.3 < ob.1 {
                    continue;
                }
                if let Some(g) = k
                    .overlay(&old.geometry, &cur.geometry, Overlay::Intersection)?
                    .and_then(polygonal_only)
                {
                    if k.area(&g)? / 1e6 >= history::SPEECH_KM2 * 0.25 {
                        out.push((old.family, cur.family, g));
                    }
                }
            }
        }
        Ok(out)
    }

    /// Generate language families, expansions, relict pockets, and dialect branches using
    /// `forming` (zero `StationGrid`).
    pub fn spread(inputs: &LanguageInputs<'_>, c: &LanguageControls) -> Result<Self, String> {
        if !(c.diversity.is_finite() && c.diversity > 0.) {
            return Err("Language diversity must be above nought".into());
        }
        let env = LangEnv::new(inputs)?;
        let share = share_m2(c);
        let (homelands, wanted) = select_homelands(&env, share)?;
        if homelands.is_empty() {
            return Ok(Self {
                wanted,
                frame: Some(inputs.frame),
                wrap: inputs.wrap,
                ..Default::default()
            });
        }
        let spread = initial_spread(&env, &homelands)?;
        let (oldest_extents, neighbours) = (spread.extents, spread.neighbours);
        let voices = assign_voices(&homelands, &neighbours, inputs.seed);
        let mut families: Vec<Family> = homelands
            .iter()
            .zip(voices)
            .enumerate()
            .map(|(n, (h, voice))| Family {
                id: inputs.lineage.own(
                    "language family",
                    &format!("{n}:{:.0}:{:.0}", h.at[0], h.at[1]),
                ),
                homeland: h.at,
                voice,
                homeground: h.homeground,
                expansion: None,
                kept: 1.,
            })
            .collect();
        let mut current_extents = oldest_extents.clone();
        history::expand(&env, &mut current_extents, &mut families, c, share)?;
        let (branches, branch_extents) = branches::part(
            &env,
            &current_extents,
            &oldest_extents,
            &families,
            branches::SHARE * share,
        )?;
        Ok(Self {
            families,
            branches,
            wanted,
            frame: Some(inputs.frame),
            wrap: inputs.wrap,
            current_extents,
            oldest_extents,
            branch_extents,
        })
    }
}

pub(super) struct LangEnv<'a> {
    pub inputs: &'a LanguageInputs<'a>,
    pub land_union: Geometry,
    pub land_area_m2: f64,
    pub mesh_m: f64,
    pub river_segs: Vec<(Bounds, Point, Point)>,
    pub river_radius_m: f64,
}

impl<'a> LangEnv<'a> {
    fn new(inputs: &'a LanguageInputs<'a>) -> Result<Self, String> {
        let span = (inputs.frame.2 - inputs.frame.0).min(inputs.frame.3 - inputs.frame.1);
        let raw_base = inputs.detail.map_or_else(
            || (span / 60.).clamp(10_000., 24_000.),
            crate::detail::DetailMap::base_m,
        );
        let mesh_m = if span >= 1_500_000. {
            raw_base.max(LANG_WORLD_MESH_FLOOR_M)
        } else {
            raw_base.max(10_000.)
        };
        let land_union = match inputs.land {
            Some(g) => g.clone(),
            None => derive_land_mask(inputs, mesh_m)?,
        };
        let land_area_m2 = inputs.kernel.area(&land_union)?;
        let river_segs = collect_perennial_rivers(inputs.water);
        let river_radius_m = (mesh_m * 0.9).max(12_000.);
        Ok(Self {
            inputs,
            land_union,
            land_area_m2,
            mesh_m,
            river_segs,
            river_radius_m,
        })
    }

    pub fn near_river(&self, p: Point) -> bool {
        let r = self.river_radius_m;
        let r2 = r * r;
        self.river_segs.iter().any(|&(b, a, c)| {
            p[0] >= b.0 - r
                && p[0] <= b.2 + r
                && p[1] >= b.1 - r
                && p[1] <= b.3 + r
                && seg_dist2(p, a, c) <= r2
        })
    }

    pub fn dist(&self, a: Point, b: Point) -> f64 {
        let mut dx = (a[0] - b[0]).abs();
        if let Some(w) = self.inputs.wrap.filter(|&w| w > 0.) {
            dx = dx.min((w - dx).abs());
        }
        dx.hypot(a[1] - b[1])
    }

    pub fn warp_swell(&self) -> Swell {
        let span = (self.inputs.frame.2 - self.inputs.frame.0)
            .min(self.inputs.frame.3 - self.inputs.frame.1);
        if span < 1_000_000. {
            Swell {
                strength: (LANG_WARP_STRENGTH_M * 0.35).min(span * 0.02),
                scale_m: (LANG_WARP_SCALE_M * 0.4).min(span * 0.3),
            }
        } else {
            Swell {
                strength: LANG_WARP_STRENGTH_M,
                scale_m: LANG_WARP_SCALE_M,
            }
        }
    }

    pub fn pace_swell(&self) -> Swell {
        let span = (self.inputs.frame.2 - self.inputs.frame.0)
            .min(self.inputs.frame.3 - self.inputs.frame.1);
        Swell {
            strength: LANG_PACE_STRENGTH,
            scale_m: LANG_PACE_SCALE_M.min((span * 0.4).max(self.mesh_m * 4.)),
        }
    }
}

fn derive_land_mask(inputs: &LanguageInputs<'_>, mesh_m: f64) -> Result<Geometry, String> {
    let edge = match inputs.detail {
        Some(dm) => forming::Edge::still_detail(inputs.seed, "language coast", dm),
        None => forming::Edge::still(inputs.seed, "language coast", mesh_m),
    };
    let mask = forming::level(
        inputs.kernel,
        inputs.outline,
        &|p| Ok((inputs.sample)(p)?.height),
        forming::Contour {
            level: 0.,
            above: true,
            mesh_m,
        },
        &edge,
    )?;
    Ok(mask
        .and_then(polygonal_only)
        .unwrap_or_else(|| inputs.outline.clone()))
}

struct HomelandSeed {
    at: Point,
    homeground: Homeground,
    coast: f64,
}

fn share_m2(c: &LanguageControls) -> f64 {
    LAND_PER_FAMILY_M2 / c.diversity.max(0.05)
}

#[derive(Clone, Copy)]
pub(super) struct Going {
    pub high: f64,
    pub dry: f64,
    pub cold: f64,
}
impl Going {
    pub fn of(s: &Site) -> Self {
        Self {
            high: (1. - s.height.max(0.) / HIGH_GROUND_M).max(0.15),
            dry: (s.climate.rainfall_mm_year / DRY_RAIN_MM).clamp(0.25, 1.),
            cold: ((s.climate.temperature_c + 10.) / 15.).clamp(0.2, 1.),
        }
    }
    pub fn pace(self) -> f64 {
        self.high * self.dry * self.cold
    }
}

pub(super) fn raw_pace(site: &Site, near_river: bool) -> f64 {
    if site.height < 0. {
        return ACROSS_SEA;
    }
    Going::of(site).pace() * if near_river { ALONG_RIVERS } else { 1. }
}

pub(super) fn habitable(site: &Site, near_river: bool) -> f64 {
    if site.height < 0. {
        return 0.;
    }
    let mild = (-((site.climate.temperature_c - MILD_C) / MILD_SPAN_C).powi(2)).exp();
    let watered = (site.climate.rainfall_mm_year / WATERED_MM).min(1.);
    let low = (-site.height.max(0.) / LOW_M).exp();
    mild * watered * low * if near_river { BY_RIVER } else { 1. }
}

fn select_homelands(env: &LangEnv<'_>, share: f64) -> Result<(Vec<HomelandSeed>, u32), String> {
    let count = (env.land_area_m2 / share).round().max(1.) as usize;
    let spacing = HOMELAND_SPACING * share.sqrt();
    let step = (spacing / 3.5).clamp(env.mesh_m, 120_000.);
    let draw = Chance::for_seed(env.inputs.seed, "language homelands");
    let b = env.inputs.frame;
    let nx = (((b.2 - b.0) / step).ceil() as usize).max(1);
    let ny = (((b.3 - b.1) / step).ceil() as usize).max(1);
    let mut cands = Vec::with_capacity(nx * ny / 2);
    for iy in 0..ny {
        for ix in 0..nx {
            let p = [
                b.0 + (ix as f64 + draw.between([ix as f64, iy as f64], [0.2, 0.8])) * step,
                b.1 + (iy as f64 + draw.between([ix as f64 + 0.5, iy as f64], [0.2, 0.8])) * step,
            ];
            if p[0] > b.2 || p[1] > b.3 {
                continue;
            }
            let site = (env.inputs.sample)(p)?;
            if site.height < 0. {
                continue;
            }
            let river = env.near_river(p);
            let w = habitable(&site, river);
            if w > 0. {
                cands.push((p, site, river, w));
            }
        }
    }
    let mut weights: Vec<f64> = cands.iter().map(|c| c.3).collect();
    let mut chosen = vec![];
    for n in 0..count {
        let Some(idx) = ticket(draw.unit([n as f64, 0.]), &weights) else {
            break;
        };
        let (at, site, river, _) = cands[idx];
        chosen.push(HomelandSeed {
            at,
            homeground: Homeground {
                temperature_c: site.climate.temperature_c,
                rainfall_mm: site.climate.rainfall_mm_year,
                height_m: site.height,
                river,
            },
            coast: site.coast,
        });
        for (i, w) in weights.iter_mut().enumerate() {
            if env.dist(at, cands[i].0) < spacing {
                *w = 0.;
            }
        }
    }
    Ok((chosen, count as u32))
}

struct InitialSpread {
    extents: Vec<FamilyExtent>,
    neighbours: Vec<BTreeSet<usize>>,
}

fn initial_spread(env: &LangEnv<'_>, homelands: &[HomelandSeed]) -> Result<InitialSpread, String> {
    let seeds: Vec<Seed> = homelands
        .iter()
        .enumerate()
        .map(|(n, h)| Seed {
            at: h.at,
            cause: Some(env.inputs.lineage.own("lang-seed", &n.to_string())),
            km2: f64::INFINITY,
            reach_m: f64::INFINITY,
        })
        .collect();
    let places = run_partition(env, &seeds, "language fronts", 0)?;
    let mut geoms: Vec<Vec<Geometry>> = vec![vec![]; homelands.len()];
    let mut orphans = vec![];
    let mut place_fam: Vec<Option<usize>> = vec![None; places.len()];
    for (pi, place) in places.iter().enumerate() {
        let clipped = env
            .inputs
            .kernel
            .overlay(&place.geometry, &env.land_union, Overlay::Intersection)?
            .and_then(polygonal_only);
        let Some(g) = clipped else { continue };
        let fam = place
            .cause
            .and_then(|cid| seeds.iter().position(|s| s.cause == Some(cid)));
        if let Some(f) = fam {
            place_fam[pi] = Some(f);
            geoms[f].push(g);
        } else {
            orphans.push((pi, g));
        }
    }
    for (pi, g) in orphans {
        let pt = xy(env.inputs.kernel.interior_position(&g)?);
        let nearest = (0..homelands.len())
            .min_by(|&a, &b| {
                env.dist(pt, homelands[a].at)
                    .total_cmp(&env.dist(pt, homelands[b].at))
            })
            .unwrap_or(0);
        place_fam[pi] = Some(nearest);
        geoms[nearest].push(g);
    }
    let mut neighbours = vec![BTreeSet::new(); homelands.len()];
    for (pi, place) in places.iter().enumerate() {
        let Some(fa) = place_fam[pi] else { continue };
        for &(nb, _) in &place.neighbours {
            if let Some(fb) = place_fam.get(nb).copied().flatten().filter(|&fb| fb != fa) {
                neighbours[fa].insert(fb);
                neighbours[fb].insert(fa);
            }
        }
    }
    let mut out = vec![];
    for (f, gs) in geoms.into_iter().enumerate() {
        if let Some(u) = union_polygonal(env.inputs.kernel, &gs)? {
            let area_km2 = env.inputs.kernel.area(&u)? / 1e6;
            out.push(FamilyExtent {
                family: f as u16,
                geometry: u,
                area_km2,
            });
        }
    }
    cover_missing_land(env, homelands, &mut out)?;
    Ok(InitialSpread {
        extents: out,
        neighbours,
    })
}

fn cover_missing_land(
    env: &LangEnv<'_>,
    homelands: &[HomelandSeed],
    out: &mut Vec<FamilyExtent>,
) -> Result<(), String> {
    let k = env.inputs.kernel;
    let covered_geoms: Vec<Geometry> = out.iter().map(|e| e.geometry.clone()).collect();
    let uncovered = match union_polygonal(k, &covered_geoms)? {
        Some(cov) => k
            .overlay(&env.land_union, &cov, Overlay::Difference)?
            .and_then(polygonal_only),
        None => polygonal_only(env.land_union.clone()),
    };
    let Some(uncovered) = uncovered else {
        return Ok(());
    };
    let mut additions: BTreeMap<usize, Vec<Geometry>> = BTreeMap::new();
    for part in poly_parts(&uncovered) {
        if k.area(&part)? <= 1. {
            continue;
        }
        let pt = xy(k.interior_position(&part)?);
        let nearest = (0..homelands.len())
            .min_by(|&a, &b| {
                env.dist(pt, homelands[a].at)
                    .total_cmp(&env.dist(pt, homelands[b].at))
            })
            .unwrap_or(0);
        additions.entry(nearest).or_default().push(part);
    }
    for (f, mut parts) in additions {
        if let Some(existing) = out.iter_mut().find(|e| e.family as usize == f) {
            parts.push(existing.geometry.clone());
            if let Some(u) = union_polygonal(k, &parts)? {
                existing.area_km2 = k.area(&u)? / 1e6;
                existing.geometry = u;
            }
        } else if let Some(u) = union_polygonal(k, &parts)? {
            let area_km2 = k.area(&u)? / 1e6;
            out.push(FamilyExtent {
                family: f as u16,
                geometry: u,
                area_km2,
            });
        }
    }
    Ok(())
}

pub(super) fn run_partition(
    env: &LangEnv<'_>,
    seeds: &[Seed],
    purpose: &str,
    salt: u64,
) -> Result<Vec<forming::Place>, String> {
    let ground = FormGround {
        area: env.inputs.outline,
        parts: &[],
    };
    let style = Style {
        purpose,
        seed: env.inputs.seed ^ salt,
        mesh_m: env.mesh_m,
        detail: env.inputs.detail,
        sample: &|p| {
            let s = (env.inputs.sample)(p)?;
            Ok((s, env.near_river(p)))
        },
        favour: &|&(s, r)| (raw_pace(&s, r) / ALONG_RIVERS).clamp(0.02, 1.0),
        toll: &|_, _| 0.,
        drag: None,
        seeds: seeds.to_vec(),
        scattered: None,
        extent: Extent::Partition {
            least_km2: history::SPEECH_KM2,
        },
        pace: env.pace_swell(),
        warp: env.warp_swell(),
    };
    forming::form(env.inputs.kernel, &ground, &style)
}

/// Terrain/climate affinity for each base naming voice so families tend to sound like their
/// homeland while adjacent families still diverge.
fn voice_affinity(voice: &str, h: &HomelandSeed) -> f64 {
    let bump = |cond: bool, v: f64| if cond { v } else { 0. };
    let cold = h.homeground.temperature_c < 7.;
    let warm = h.homeground.temperature_c > 18.;
    let dry = h.homeground.rainfall_mm < 450.;
    let coastal = h.coast >= 0. && h.coast < 80_000.;
    let high = h.homeground.height_m > 600.;
    match voice {
        "fjords" => 0.6 + bump(cold, 1.1) + bump(coastal || high, 0.5),
        "wadis" => 0.5 + bump(dry, 1.3) + bump(warm, 0.6),
        "costa" => 0.7 + bump(warm && !dry, 0.8) + bump(coastal, 0.6),
        "isles" => 0.6 + bump(coastal, 1.0) + bump(!dry, 0.4),
        _ => 0.8 + bump(!cold && !dry, 0.6) + bump(h.homeground.river, 0.5),
    }
}

fn assign_voices(
    homelands: &[HomelandSeed],
    neighbours: &[BTreeSet<usize>],
    seed: u64,
) -> Vec<Voice> {
    let draw = Chance::for_seed(seed, "language voices");
    let mut voices: Vec<Voice> = Vec::with_capacity(homelands.len());
    for (n, (h, nbs)) in homelands.iter().zip(neighbours).enumerate() {
        let taken: Vec<&str> = nbs
            .iter()
            .filter_map(|&m| voices.get(m).map(|v| v.culture.as_str()))
            .collect();
        let weights: Vec<f64> = VOICES
            .iter()
            .map(|v| voice_affinity(v, h) * if taken.contains(v) { 0.05 } else { 1. })
            .collect();
        let pick = ticket(draw.unit([n as f64, 1.]), &weights).unwrap_or(0);
        voices.push(Voice::simple(
            VOICES[pick],
            seed ^ (n as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15),
        ));
    }
    voices
}

pub(super) fn polygonal_only(g: Geometry) -> Option<Geometry> {
    let mut polys = vec![];
    collect_polys(g, &mut polys);
    match polys.len() {
        0 => None,
        1 => Some(Geometry::Polygon {
            coordinates: polys.pop().unwrap(),
        }),
        _ => Some(Geometry::MultiPolygon { coordinates: polys }),
    }
}

fn collect_polys(g: Geometry, out: &mut Vec<Vec<Vec<Position>>>) {
    match g {
        Geometry::Polygon { coordinates } => out.push(coordinates),
        Geometry::MultiPolygon { coordinates } => out.extend(coordinates),
        Geometry::GeometryCollection { geometries } => {
            for p in geometries {
                collect_polys(p, out);
            }
        }
        _ => {}
    }
}

pub(super) fn union_polygonal(
    k: &dyn SpatialKernel,
    geoms: &[Geometry],
) -> Result<Option<Geometry>, String> {
    match geoms.len() {
        0 => Ok(None),
        1 => Ok(polygonal_only(geoms[0].clone())),
        _ => Ok(k.union_all(geoms)?.and_then(polygonal_only)),
    }
}

fn collect_perennial_rivers(water: &WaterNetwork) -> Vec<(Bounds, Point, Point)> {
    let mut segs = vec![];
    for r in water.reaches.iter().filter(|r| r.perennial) {
        for path in crate::spatial::trace_paths(&r.geometry) {
            for w in path.windows(2) {
                let (a, b) = (xy(w[0]), xy(w[1]));
                segs.push((
                    Bounds(
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[0].max(b[0]),
                        a[1].max(b[1]),
                    ),
                    a,
                    b,
                ));
            }
        }
    }
    segs
}

fn seg_dist2(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0. {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0., 1.)
    } else {
        0.
    };
    let (px, py) = (a[0] + t * dx, a[1] + t * dy);
    (p[0] - px).powi(2) + (p[1] - py).powi(2)
}

pub(super) fn ranked(weights: &[f64], draw: Chance) -> Vec<usize> {
    let mut keyed: Vec<(usize, f64)> = weights
        .iter()
        .enumerate()
        .map(|(f, &w)| (f, order(w, draw.unit([f as f64, 2.]))))
        .collect();
    keyed.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    keyed.into_iter().map(|(f, _)| f).collect()
}
