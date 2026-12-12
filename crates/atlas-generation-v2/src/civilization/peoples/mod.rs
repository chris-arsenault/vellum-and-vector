//! Cultures, living languages, and faiths formed off the station lattice via
//! [`crate::forming`] and grounded in [`crate::civilization::WorldChronicle`] and
//! [`crate::languages::LanguageFamilies`].
//!
//! - **Non-covering World map:** majority `Lands` use `forming::form_by_seed` with
//!   `Extent::Budget` over peopled ground; unpeopled ice, polar, hyper-arid, dangerous
//!   country, and remote wilds hold no culture (`at(p) == None`).
//! - **Nested presence with shares:** each homeland keeps a nested `Heartland`
//!   (isolationist heartlands guarantee `>= 90%` own folk), overlapping causal `Ranges`
//!   (open-border frontiers, conquered/overrun substrates, trade diasporas), contrasting
//!   `Regional Traditions`, and crystallized `Blended Cultures` at trade hubs.
//! - **Decoupled identities:** cultures hold weighted preferences over languages and
//!   faiths; `Common Tongues` run along maritime/river/door corridors; `Spreading Faiths`
//!   cross cultural borders, form `Syncretic Faiths` on non-exclusive overlap, and split
//!   into `Schisms` only for explicit spatial or conquest causes.
use super::ancestries::Ancestry;
use super::catalogues::Living;
use super::catalogues::{
    devotion::DevotionFacts,
    folk::{FolkKind, EMERGENT_NICHE_FIT},
    ways::{compose_ways, LIVINGS},
    GroundInputs, GroundReader, PointGround,
};
use super::chronicle::{EventKind, PlaceRole, WorldChronicle, TRADE_HORIZON_M};
use super::*;
use crate::{
    chance::{ticket, Chance},
    continents::Continents,
    crafts::{Craft, Magic},
    ecology::{Biomes, Cover, NaturalRegions, Relief, Wildlife},
    forming::{
        self, Edge as FormEdge, Extent as FormExtent, Ground as FormGround, Seed, Style, Swell,
    },
    hydrology::WaterNetwork,
    languages::{
        self, BaseVoice, Branch, BranchExtent, FamilyExtent, LanguageFamilies, LanguageLookup,
        Voice,
    },
};
use atlas_catalogue::{CatalogueItem, Closed};
use atlas_map::regions::parts as poly_parts;

mod blends;
mod faiths;
mod homelands;
mod lookup;
#[cfg(test)]
mod tests;

pub use lookup::{CultureLookup, PointDemographics, SpokenLanguage};

/// Unseated peopled land (km²) per rural homeland at default `diversity = 0.5`.
pub const RURAL_HOMELAND_KM2: f64 = 650_000.;
/// Nominal majority `Land` area budget (km²) and travel reach (m) per culture at default
/// openness (`0.5`), leaving wilderness and unpeopled frontiers genuinely empty.
pub const CULTURE_LAND_KM2: f64 = 380_000.;
pub const CULTURE_REACH_M: f64 = 750_000.;
/// World-fixed `forming` pace and edge-warp swells for culture & faith shapes.
pub const CULTURE_PACE_STRENGTH: f64 = 0.40;
pub const CULTURE_PACE_SCALE_M: f64 = 185_000.;
pub const CULTURE_WARP_STRENGTH_M: f64 = 36_000.;
pub const CULTURE_WARP_SCALE_M: f64 = 150_000.;
/// Minimum working mesh spacing (m) on continental worlds.
pub const CULTURE_WORLD_MESH_FLOOR_M: f64 = 20_000.;
/// Physical barrier tolls (m) paid by advancing culture and faith fronts.
pub const CREST_TOLL_M: f64 = 250_000.;
pub const UPLAND_TOLL_M: f64 = 75_000.;
pub const RIVER_TOLL_M: f64 = 155_000.;
pub const REGION_TOLL_M: f64 = 48_000.;
pub const ARID_TOLL_M: f64 = 160_000.;
pub const DANGER_TOLL_M: f64 = 400_000.;
/// Minimum own-folk share inside an isolationist `Heartland` (`openness <= 0.25`).
pub const HEARTLAND_MIN_SHARE: f64 = 0.90;
pub const ISOLATIONIST_OPENNESS: f64 = 0.25;
/// Share of a homeland's `Land` budget held as its nested `Heartland`, scaled by `1 - openness`.
pub const HEARTLAND_AREA_FACTOR: f64 = 0.35;
/// Open-border frontier range width (m) before `openness * (0.4 + 1.2 * contact)`.
pub const FRONTIER_BASE_M: f64 = 140_000.;
/// Radius (m) of a conquered-city substrate halo and blended hub footprint.
pub const SUBSTRATE_HALO_M: f64 = 120_000.;
pub const HUB_BLEND_RADIUS_M: f64 = 90_000.;
/// Width (m) of trade-diaspora and common-tongue corridors.
pub const DIASPORA_WIDTH_M: f64 = 45_000.;
pub const COMMON_TONGUE_WIDTH_M: f64 = 40_000.;
/// Crystallization rule for a Blended Culture at a chronicle hub.
pub const BLEND_MAX_SINGLE_SHARE: f64 = 0.65;
pub const BLEND_MIN_PARTNER_SHARE: f64 = 0.20;
/// Minimum area (km²) and share of parent `Land` for a `Regional Tradition`.
pub const TRADITION_MIN_KM2: f64 = 25_000.;
pub const TRADITION_MIN_SHARE: f64 = 0.15;
pub const COAST_TRADITION_M: f64 = 35_000.;
pub const RIVER_TRADITION_M: f64 = 25_000.;
/// Base spreading-faith area budget (km²) scaled by `faith_reach` and `spreading_propensity`.
pub const FAITH_BUDGET_BASE_KM2: f64 = 450_000.;
/// Maximum `exclusiveness` for a spreading faith to syncretize on ancestral overlap.
pub const SYNCRETISM_MAX_EXCL: f64 = 0.55;
/// Minimum surviving area (km²) for any cultural/faith polygon or schism component.
pub const MIN_AREA_KM2: f64 = 12_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Affiliation {
    Culture,
    Heartland,
    Range,
    Language,
    Dialect,
    CommonTongue,
    Faith,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dialect {
    pub branch: Branch,
    pub family: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FolkRank {
    Family,
    People,
    Tradition,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Pattern {
    Nucleated,
    Dispersed,
    Mobile,
    Urban,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Governance {
    Kingship,
    Council,
    Merchants,
    Temple,
    Clans,
    Khanate,
}
impl Governance {
    pub const ALL: [Self; 6] = [
        Self::Kingship,
        Self::Council,
        Self::Merchants,
        Self::Temple,
        Self::Clans,
        Self::Khanate,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kinship {
    Clan,
    Lineage,
    Household,
    Guild,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Building {
    Stone,
    Timber,
    Earth,
    Hide,
    Living,
}
impl Building {
    pub const ALL: [Self; 5] = [
        Self::Stone,
        Self::Timber,
        Self::Earth,
        Self::Hide,
        Self::Living,
    ];
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Rite {
    Burial,
    Pyre,
    Salt,
    Ice,
    Exposure,
}
impl Rite {
    pub const ALL: [Self; 5] = [
        Self::Burial,
        Self::Pyre,
        Self::Salt,
        Self::Ice,
        Self::Exposure,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Practice {
    pub craft: Craft,
    pub depth: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ways {
    pub livings: [f64; 5],
    pub pattern: Pattern,
    pub urbanism: f64,
    pub governance: Governance,
    pub kinship: Kinship,
    pub building: Building,
    pub rite: Rite,
    pub crafts: Vec<Practice>,
    pub terraces: bool,
    pub irrigation: bool,
    pub seafaring: f64,
}
impl Ways {
    pub fn living(&self, l: Living) -> f64 {
        self.livings[l as usize]
    }
    pub fn practises(&self, c: Craft) -> f64 {
        self.crafts
            .iter()
            .find(|p| p.craft == c)
            .map_or(0., |p| p.depth)
    }
    pub fn chief(&self) -> Living {
        Living::ALL
            .into_iter()
            .max_by(|a, b| self.living(*a).total_cmp(&self.living(*b)))
            .unwrap_or(Living::Cultivation)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folk {
    pub id: Id,
    pub parent: Option<Id>,
    pub rank: FolkRank,
    pub family: Id,
    pub ancestry: Ancestry,
    pub origin: Point,
    pub voice: Voice,
    pub ways: Ways,
    pub focus: Option<Living>,
    pub name: Option<String>,
    pub branch: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folk_kind: Option<FolkKind>,
    #[serde(default)]
    pub openness: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blended_from: Vec<(Id, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause_id: Option<Id>,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Devotion {
    Hearth,
    Memory,
    Deep,
    Witness,
    Grove,
    Threshold,
    Walk,
    Ancestors,
    Sky,
    Land,
}
impl Devotion {
    pub const ALL: [Self; 10] = [
        Self::Hearth,
        Self::Memory,
        Self::Deep,
        Self::Witness,
        Self::Grove,
        Self::Threshold,
        Self::Walk,
        Self::Ancestors,
        Self::Sky,
        Self::Land,
    ];
    /// The devotion a craft gives rise to.
    pub fn of(c: Craft) -> Self {
        match c {
            Craft::Fire => Self::Hearth,
            Craft::Aurora => Self::Memory,
            Craft::Pressure => Self::Deep,
            Craft::Salt => Self::Witness,
            Craft::Greenwood => Self::Grove,
            Craft::Veil => Self::Threshold,
            Craft::Hallowed => Self::Walk,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Faith {
    pub id: Id,
    pub parent: Option<Id>,
    pub devotion: Devotion,
    pub origin: Point,
    pub voice: Voice,
    pub vow: bool,
    pub spreading: bool,
    pub name: Option<String>,
    #[serde(default)]
    pub exclusiveness: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub syncretic_of: Vec<Devotion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause_id: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RangeKind {
    Frontier,
    Substrate,
    Diaspora,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LandExtent {
    #[serde(with = "crate::store::compact_id")]
    pub culture: Id,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub area_km2: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeartlandExtent {
    #[serde(with = "crate::store::compact_id")]
    pub culture: Id,
    pub openness: f64,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CultureRange {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(with = "crate::store::compact_id")]
    pub culture: Id,
    pub kind: RangeKind,
    pub strength: f64,
    pub cause: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause_id: Option<Id>,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommonTongue {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    #[serde(with = "crate::store::compact_id")]
    pub hub: Id,
    pub voice: Voice,
    pub cause: String,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FaithExtent {
    #[serde(with = "crate::store::compact_id")]
    pub faith: Id,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
    pub area_km2: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Extent {
    #[serde(with = "crate::store::compact_id")]
    pub id: Id,
    pub kind: Affiliation,
    #[serde(with = "crate::store::compact_geometry")]
    pub geometry: Geometry,
}

/// Backward-compatible single-point summary returned by [`CultureLookup::at`].
#[derive(Clone, Copy, Debug)]
pub struct Folkways<'a> {
    pub people: &'a Folk,
    pub minority: Option<(&'a Folk, f64)>,
    pub former: Option<&'a Folk>,
    pub faith: Option<&'a Faith>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Homeland {
    pub id: Id,
    pub name: String,
    pub at: Point,
    #[serde(default)]
    pub ancestry: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CultureControls {
    pub diversity: f64,
    pub familiar: f64,
    pub ancestries: Vec<String>,
    pub excluded: Vec<String>,
    pub expansion: f64,
    pub contact: f64,
    pub faith_reach: f64,
    pub homelands: Vec<Homeland>,
}
impl Default for CultureControls {
    fn default() -> Self {
        Self {
            diversity: 0.5,
            familiar: 0.6,
            ancestries: vec![],
            excluded: vec![],
            expansion: 0.5,
            contact: 0.5,
            faith_reach: 0.5,
            homelands: vec![],
        }
    }
}

/// Off-lattice inputs for [`Cultures::generate_formed`].
pub struct CultureInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub wrap: Option<f64>,
    pub terrain: Option<&'a crate::elevation::Terrain>,
    pub continents: &'a Continents,
    pub natural: &'a NaturalRegions,
    pub biomes: Option<&'a Biomes>,
    pub cover: Option<&'a Cover>,
    pub wildlife: Option<&'a Wildlife>,
    pub water: &'a WaterNetwork,
    pub magic: &'a Magic<'a>,
    pub families: Option<&'a LanguageFamilies>,
    pub chronicle: Option<&'a WorldChronicle>,
    pub lineage: Lineage,
    pub seed: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cultures {
    pub folk: Vec<Folk>,
    pub faiths: Vec<Faith>,
    pub extents: Vec<Extent>,
    pub languages: Vec<languages::Family>,
    pub dialects: Vec<Dialect>,
    #[serde(default)]
    pub common_tongues: Vec<CommonTongue>,
    #[serde(default)]
    pub frame: Option<Bounds>,
    #[serde(default)]
    pub wrap: Option<f64>,
    #[serde(default)]
    pub lands: Vec<LandExtent>,
    #[serde(default)]
    pub heartlands: Vec<HeartlandExtent>,
    #[serde(default)]
    pub traditions: Vec<LandExtent>,
    #[serde(default)]
    pub blends: Vec<LandExtent>,
    #[serde(default)]
    pub ranges: Vec<CultureRange>,
    #[serde(default)]
    pub faith_extents: Vec<FaithExtent>,
    #[serde(default)]
    pub lang_extents: Vec<FamilyExtent>,
    #[serde(default)]
    pub branch_extents: Vec<BranchExtent>,
}

impl Cultures {
    pub fn lookup<'a>(&'a self, k: &'a dyn SpatialKernel) -> Result<CultureLookup<'a>, String> {
        CultureLookup::new(k, self)
    }

    pub fn get_folk(&self, id: Id) -> Option<&Folk> {
        self.folk.iter().find(|f| f.id == id)
    }

    pub fn get_faith(&self, id: Id) -> Option<&Faith> {
        self.faiths.iter().find(|f| f.id == id)
    }

    pub fn people_of<'a>(&'a self, f: &'a Folk) -> &'a Folk {
        match f.rank {
            FolkRank::Tradition if f.blended_from.is_empty() => {
                f.parent.and_then(|p| self.get_folk(p)).unwrap_or(f)
            }
            _ => f,
        }
    }

    /// Generate cultures, living languages, and faiths off the station lattice using
    /// `forming` and `WorldChronicle`. Refined Regions/Cities inherit their parent's cast
    /// and shapes clipped to the local frame.
    pub fn generate_formed(
        inputs: &CultureInputs<'_>,
        controls: &CultureControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        validate_controls(controls)?;
        if let Some(parent) = parent {
            return inherit_parent(inputs, parent);
        }
        let reader = GroundReader::new(&GroundInputs {
            kernel: inputs.kernel,
            terrain: inputs.terrain,
            natural: inputs.natural,
            biomes: inputs.biomes,
            cover: inputs.cover,
            wildlife: inputs.wildlife,
            magic: inputs.magic,
            water: inputs.water,
        })?;
        let lang = inputs
            .families
            .map(|f| f.lookup(inputs.kernel))
            .transpose()?;
        let land_union = union_land(inputs)?;
        let Some(land_union) = land_union else {
            return Ok(Self {
                frame: Some(inputs.frame),
                wrap: inputs.wrap,
                ..Default::default()
            });
        };

        let mut out = Self {
            frame: Some(inputs.frame),
            wrap: inputs.wrap,
            languages: inputs
                .families
                .map(|f| f.families.clone())
                .unwrap_or_default(),
            dialects: inputs
                .families
                .map(|f| {
                    f.branches
                        .iter()
                        .map(|b| Dialect {
                            branch: b.clone(),
                            family: f.families[b.family as usize].id,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            lang_extents: inputs
                .families
                .map(|f| f.current_extents.clone())
                .unwrap_or_default(),
            branch_extents: inputs
                .families
                .map(|f| f.branch_extents.clone())
                .unwrap_or_default(),
            ..Default::default()
        };

        let draw = Chance::for_seed(inputs.seed, "cultures");
        let cast = homelands::build_cast(inputs, &reader, lang.as_ref(), controls, draw)?;
        homelands::form_lands_heartlands_traditions(
            inputs,
            &reader,
            &land_union,
            &cast,
            draw,
            &mut out,
        )?;
        blends::build_blends_ranges_tongues(
            inputs,
            &reader,
            &land_union,
            controls,
            draw,
            &mut out,
        )?;
        faiths::build_faiths(inputs, &reader, &land_union, controls, draw, &mut out)?;
        out.extents = collect_extents(&out);
        Ok(out)
    }

    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out = vec![];
        for e in &self.extents {
            if let Some((kind, facts)) = self.extent_feature(e) {
                out.push(feature(e.id, "cultures", kind, e.geometry.clone(), facts));
            }
        }
        out
    }

    fn extent_feature(&self, e: &Extent) -> Option<(&'static str, Value)> {
        match e.kind {
            Affiliation::Culture => {
                let f = self.get_folk(e.id)?;
                let kind = if f.rank == FolkRank::Tradition && f.blended_from.is_empty() {
                    "regional-tradition"
                } else {
                    "cultural-region"
                };
                Some((kind, self.folk_facts(f)))
            }
            Affiliation::Heartland => {
                let h = self
                    .heartlands
                    .iter()
                    .find(|h| child(h.culture, "heartland") == e.id)?;
                let f = self.get_folk(h.culture)?;
                Some((
                    "cultural-heartland",
                    json!({
                        "culture": h.culture,
                        "ancestry": f.ancestry,
                        "openness": (h.openness * 100.).round() / 100.,
                        "cause": f.cause,
                    }),
                ))
            }
            Affiliation::Range => {
                let r = self.ranges.iter().find(|r| r.id == e.id)?;
                Some((
                    "cultural-range",
                    json!({
                        "culture": r.culture,
                        "rangeKind": r.kind,
                        "strength": (r.strength * 100.).round() / 100.,
                        "cause": r.cause,
                        "causeId": r.cause_id,
                    }),
                ))
            }
            Affiliation::Language => Some(("language-region", self.language_facts(e.id))),
            Affiliation::Dialect => {
                let d = self.dialects.iter().find(|d| d.branch.id == e.id)?;
                Some((
                    "language-branch",
                    json!({
                        "family": d.family,
                        "cause": d.branch.cause,
                        "voice": d.branch.voice.culture,
                        "drift": d.branch.voice.drift,
                    }),
                ))
            }
            Affiliation::CommonTongue => {
                let ct = self.common_tongues.iter().find(|c| c.id == e.id)?;
                Some((
                    "common-tongue",
                    json!({
                        "hub": ct.hub,
                        "voice": ct.voice.culture,
                        "blend": ct.voice.blend,
                        "cause": ct.cause,
                    }),
                ))
            }
            Affiliation::Faith => {
                let f = self.get_faith(e.id)?;
                Some((
                    "faith-region",
                    json!({
                        "devotion": f.devotion,
                        "vow": f.vow,
                        "spreading": f.spreading,
                        "parent": f.parent,
                        "exclusiveness": (f.exclusiveness * 100.).round() / 100.,
                        "syncreticOf": f.syncretic_of,
                        "cause": f.cause,
                        "causeId": f.cause_id,
                    }),
                ))
            }
        }
    }

    fn language_facts(&self, id: Id) -> Value {
        match self.languages.iter().find(|f| f.id == id) {
            Some(f) => json!({
                "family": id,
                "voice": f.voice.culture,
                "homeground": f.homeground,
                "expansion": f.expansion,
                "kept": (f.kept * 100.).round() / 100.,
            }),
            None => json!({ "family": id }),
        }
    }

    fn folk_facts(&self, f: &Folk) -> Value {
        let w = &f.ways;
        let livings: BTreeMap<_, _> = Living::ALL
            .into_iter()
            .map(|l| {
                (
                    format!("{l:?}").to_lowercase(),
                    (w.living(l) * 100.).round() / 100.,
                )
            })
            .collect();
        json!({
            "rank": f.rank,
            "parent": f.parent,
            "family": f.family,
            "branch": f.branch,
            "ancestry": f.ancestry,
            "folkLabel": f.folk_kind.as_ref().map(|k| k.label.as_str()),
            "openness": (f.openness * 100.).round() / 100.,
            "blendedFrom": f.blended_from,
            "cause": f.cause,
            "causeId": f.cause_id,
            "voice": f.voice.culture,
            "focus": f.focus,
            "living": w.chief(),
            "livings": livings,
            "pattern": w.pattern,
            "urbanism": (w.urbanism * 100.).round() / 100.,
            "governance": w.governance,
            "kinship": w.kinship,
            "building": w.building,
            "rite": w.rite,
            "terraces": w.terraces,
            "irrigation": w.irrigation,
            "seafaring": (w.seafaring * 100.).round() / 100.,
            "crafts": w.crafts,
        })
    }
}

fn validate_controls(controls: &CultureControls) -> Result<(), String> {
    for (name, v) in [
        ("diversity", controls.diversity),
        ("familiar", controls.familiar),
        ("expansion", controls.expansion),
        ("contact", controls.contact),
        ("faith_reach", controls.faith_reach),
    ] {
        if !v.is_finite() || !(0. ..=1.).contains(&v) {
            return Err(format!("Culture {name} must lie between 0 and 1"));
        }
    }
    for key in controls.ancestries.iter().chain(&controls.excluded) {
        if Ancestry::from_id(key).is_none() {
            return Err(format!("Unknown ancestry '{key}'"));
        }
    }
    Ok(())
}

fn union_land(inputs: &CultureInputs<'_>) -> Result<Option<Geometry>, String> {
    let gs: Vec<Geometry> = inputs
        .continents
        .land
        .iter()
        .map(|m| m.geometry.clone())
        .collect();
    if gs.is_empty() {
        return Ok(None);
    }
    Ok(inputs.kernel.union_all(&gs)?.and_then(polygonal_only))
}

fn inherit_parent(inputs: &CultureInputs<'_>, parent: &Cultures) -> Result<Cultures, String> {
    let k = inputs.kernel;
    let frame_rect = rectangle(inputs.frame);
    let land = union_land(inputs)?.unwrap_or_else(|| frame_rect.clone());
    let clip = |g: &Geometry| -> Result<Option<Geometry>, String> {
        Ok(k.overlay(g, &land, Overlay::Intersection)?
            .and_then(polygonal_only))
    };
    let mut out = parent.clone();
    out.frame = Some(inputs.frame);
    out.wrap = inputs.wrap;
    out.lands = filter_lands(k, &parent.lands, &clip)?;
    out.traditions = filter_lands(k, &parent.traditions, &clip)?;
    out.blends = filter_lands(k, &parent.blends, &clip)?;
    out.heartlands = parent
        .heartlands
        .iter()
        .filter_map(|h| {
            clip(&h.geometry).transpose().map(|r| {
                r.map(|geometry| HeartlandExtent {
                    culture: h.culture,
                    openness: h.openness,
                    geometry,
                })
            })
        })
        .collect::<Result<_, _>>()?;
    out.ranges = parent
        .ranges
        .iter()
        .filter_map(|r| {
            clip(&r.geometry).transpose().map(|res| {
                res.map(|geometry| CultureRange {
                    geometry,
                    ..r.clone()
                })
            })
        })
        .collect::<Result<_, _>>()?;
    out.common_tongues = parent
        .common_tongues
        .iter()
        .filter_map(|ct| {
            clip(&ct.geometry).transpose().map(|res| {
                res.map(|geometry| CommonTongue {
                    geometry,
                    ..ct.clone()
                })
            })
        })
        .collect::<Result<_, _>>()?;
    out.faith_extents = parent
        .faith_extents
        .iter()
        .filter_map(|fe| {
            clip(&fe.geometry).transpose().map(|res| {
                res.and_then(|geometry| {
                    let area_km2 = k.area(&geometry)? / 1e6;
                    Ok(FaithExtent {
                        faith: fe.faith,
                        geometry,
                        area_km2,
                    })
                })
            })
        })
        .collect::<Result<_, _>>()?;
    out.extents = collect_extents(&out);
    Ok(out)
}

type Clipper<'a> = dyn Fn(&Geometry) -> Result<Option<Geometry>, String> + 'a;

fn filter_lands(
    k: &dyn SpatialKernel,
    src: &[LandExtent],
    clip: &Clipper<'_>,
) -> Result<Vec<LandExtent>, String> {
    let mut out = vec![];
    for l in src {
        if let Some(geometry) = clip(&l.geometry)? {
            let area_km2 = k.area(&geometry)? / 1e6;
            out.push(LandExtent {
                culture: l.culture,
                geometry,
                area_km2,
            });
        }
    }
    Ok(out)
}

fn collect_extents(c: &Cultures) -> Vec<Extent> {
    let mut out = vec![];
    for l in c.lands.iter().chain(&c.blends).chain(&c.traditions) {
        out.push(Extent {
            id: l.culture,
            kind: Affiliation::Culture,
            geometry: l.geometry.clone(),
        });
    }
    for h in &c.heartlands {
        out.push(Extent {
            id: child(h.culture, "heartland"),
            kind: Affiliation::Heartland,
            geometry: h.geometry.clone(),
        });
    }
    for r in &c.ranges {
        out.push(Extent {
            id: r.id,
            kind: Affiliation::Range,
            geometry: r.geometry.clone(),
        });
    }
    for le in &c.lang_extents {
        if let Some(f) = c.languages.get(le.family as usize) {
            out.push(Extent {
                id: f.id,
                kind: Affiliation::Language,
                geometry: le.geometry.clone(),
            });
        }
    }
    for be in &c.branch_extents {
        if let Some(d) = c.dialects.get(be.branch as usize) {
            out.push(Extent {
                id: d.branch.id,
                kind: Affiliation::Dialect,
                geometry: be.geometry.clone(),
            });
        }
    }
    for ct in &c.common_tongues {
        out.push(Extent {
            id: ct.id,
            kind: Affiliation::CommonTongue,
            geometry: ct.geometry.clone(),
        });
    }
    for fe in &c.faith_extents {
        out.push(Extent {
            id: fe.faith,
            kind: Affiliation::Faith,
            geometry: fe.geometry.clone(),
        });
    }
    out
}

pub(super) fn effective_mesh_m(inputs: &CultureInputs<'_>) -> f64 {
    let span = (inputs.frame.2 - inputs.frame.0).min(inputs.frame.3 - inputs.frame.1);
    let raw_base = inputs.terrain.map_or_else(
        || (span / 30.).clamp(12_000., 45_000.),
        crate::elevation::Terrain::reading_m,
    );
    if span >= 1_500_000. {
        raw_base.max(CULTURE_WORLD_MESH_FLOOR_M)
    } else {
        raw_base.max(10_000.)
    }
}

pub(super) fn culture_swells(inputs: &CultureInputs<'_>, mesh_m: f64) -> (Swell, Swell) {
    let span = (inputs.frame.2 - inputs.frame.0).min(inputs.frame.3 - inputs.frame.1);
    let pace = Swell {
        strength: CULTURE_PACE_STRENGTH,
        scale_m: CULTURE_PACE_SCALE_M.min((span * 0.4).max(mesh_m * 4.)),
    };
    let warp_scale = CULTURE_WARP_SCALE_M.min((span * 0.3).max(mesh_m * 3.5));
    let warp_str = if span < 1_000_000. {
        (CULTURE_WARP_STRENGTH_M * 0.35)
            .max(mesh_m * 1.1)
            .min(warp_scale * 0.22)
    } else {
        CULTURE_WARP_STRENGTH_M
            .max(mesh_m * 1.4)
            .min(warp_scale * 0.24)
    };
    let warp = Swell {
        strength: warp_str,
        scale_m: warp_scale,
    };
    (pace, warp)
}

pub(super) fn capped_edge<'a>(
    seed: u64,
    purpose: &'a str,
    width_m: f64,
    mesh_m: f64,
    detail: Option<&'a crate::detail::DetailMap>,
) -> FormEdge<'a> {
    let pull = (1.5 * mesh_m).min(0.35 * width_m);
    FormEdge {
        seed,
        purpose,
        pull_m: pull,
        scale_m: (pull * 4.).max(mesh_m * 2.),
        mesh_m: mesh_m.min(width_m * 0.5).max(2_000.),
        detail,
    }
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

pub(super) fn child(parent: Id, tag: &str) -> Id {
    Id::v5(parent, tag.as_bytes())
}

pub(super) fn dist_wrap(a: Point, b: Point, wrap: Option<f64>) -> f64 {
    let mut dx = (a[0] - b[0]).abs();
    if let Some(w) = wrap.filter(|&w| w > 0.) {
        dx = dx.min((w - dx).abs());
    }
    dx.hypot(a[1] - b[1])
}
