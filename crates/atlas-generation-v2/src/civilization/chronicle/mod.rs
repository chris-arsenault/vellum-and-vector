//! World chronicle: a small, immutable historical skeleton for civilization, mirroring
//! [`crate::past::WorldPast`].
//!
//! Geography first proposes a finite set of latent [`CandidateLocus`] opportunities off
//! the station lattice (harbours, straits, navigable river mouths and confluences,
//! inter-region passes, mineral and magical hearts, Veil doors, and authored anchors).
//! None of these are published wholesale. Four explicit eras then run over the sparse
//! [`LocusGraph`] with [`crate::chance::Chance`]:
//!
//! 1. **Homelands:** Founding peoples settle regions and loci matching their folk
//!    affinities (including non-water mountain holds and forest groves), recording deep
//!    toponymic substrate from [`crate::languages::LanguageFamilies`] without equating
//!    language with people or realm.
//! 2. **Contact, trade, blending and old powers:** Inter-seat routes (including Veil-door
//!    shortcuts) activate blended merchant entrepôts, frontier markets outside
//!    isolationist homelands, and twin door ports; old powers expand, conquer (leaving
//!    cultural and linguistic substrates) and fracture or fall to real upstream threats
//!    (dragon lairs, volcanoes, Veil wild zones, salt pans), creating named ruins and
//!    refugee successors.
//! 3. **Living realms, flashpoints and sacred seats:** Living major seats claim regions
//!    within an explicit reach ceiling (leaving unclaimed borderlands and wilderness);
//!    rival border seams and dangerous-country approaches fortify into small contested
//!    keeps and watch-fortresses; major spreading faiths anchor sacred seats.
//! 4. **Rare curiosities:** An explicit, area-scaled handful of extraordinary unused loci
//!    (3-craft retreats, solitary rich mines, remote sanctuaries) earn world-map presence
//!    solely for what makes them matter, never for population size.
//!
//! A refined Region inherits its parent's [`WorldChronicle`] unchanged. Downstream
//! processes (`settlements`, `cultures`, `realms`) read this shared skeleton and realize
//! their own map features and regional fill.
use super::ancestries::Ancestry;
use super::peoples::Governance;
use super::settlements::{Order, SettlementRequest, SettlementRole};
use crate::{
    chance::Chance,
    continents::Continents,
    crafts::{Craft, LandscapeKind, Magic},
    ecology::{BodyKind, NaturalRegions, Relief, ResourceKind, Resources, Warmth, Wildlife},
    hydrology::{OutletKind, WaterNetwork},
    languages::{BranchCause, LanguageFamilies},
    spatial::{xy, Point},
};
use atlas_catalogue::Closed;
use atlas_map::{
    spatial::{Overlay, Predicate, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use crate::materials::Commodity;
use atlas_publication::identity::Lineage;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub mod eras;
pub mod folk;
pub mod graph;
pub mod loci;
pub mod regional;
pub mod siting;
pub mod summary;
#[cfg(test)]
mod tests;

/// One day's overland foot travel in metres: same-landmass locus merging radius and local
/// siting search bound.
pub const WALK_DAY_M: f64 = 25_000.;
/// Minimum published river depth in metres taking a loaded cargo boat (hydraulic geometry
/// equivalent of the kept 120 m³/s navigable river threshold).
pub const NAVIGABLE_DEPTH_M: f64 = 1.4;
/// Minimum published river depth in metres taking regional barges when activating finer
/// Region-scale places.
pub const REGION_NAVIGABLE_DEPTH_M: f64 = 0.8;
/// Fixed world-scale sampling step along coastlines (m) when evaluating natural harbours,
/// independent of mesh resolution.
pub const HARBOUR_STEP_M: f64 = 15_000.;
/// Probe radius (m) for measuring how much land arc shelters a coastal bay.
pub const HARBOUR_PROBE_M: f64 = 25_000.;
/// Minimum sheltered land-arc fraction (of 12 rays) for a bay to count as a natural
/// harbour: roughly 160°+ of enclosing land.
pub const HARBOUR_ENCLOSURE: f64 = 0.45;
/// Maximum open-water gap (m) between two distinct landmasses forming a strategic strait.
pub const STRAIT_MAX_M: f64 = 40_000.;
/// Upper area (km²) for a landmass to be treated as an island (preferential merchant-isle
/// entrepôt target).
pub const ISLAND_MAX_KM2: f64 = 150_000.;
/// Habitable land area (km²) per founding people at default `peoples = 0.5`: roughly 6
/// founding peoples across a 3.5M km² habitable world (scaling Era II–III proportionally).
pub const LAND_PER_PEOPLE_KM2: f64 = 600_000.;
/// Physical planar separation (m) preferred between Era 1 homeland cores, decoupled from
/// multimodal sea/door graph costs so oceans and Veil doors never suppress homelands on
/// other continents.
pub const HOMELAND_SPACING_M: f64 = 600_000.;
/// Maximum open-water leg (m) joined directly by a coastal sea edge in the locus graph.
pub const COASTAL_HOP_M: f64 = 800_000.;
/// Multimodal coastal freight cost ratio (five times cheaper than cart road) plus port
/// transfer overhead (m), calibrated so sea edges stay regional rather than global.
pub const SEA_COST_RATIO: f64 = 0.20;
pub const HARBOUR_TRANSFER_M: f64 = 80_000.;
/// Downstream and upstream navigable river freight ratios plus landing transfer (m).
pub const RIVER_DOWN_RATIO: f64 = 0.25;
pub const RIVER_UP_RATIO: f64 = 0.45;
pub const LANDING_TRANSFER_M: f64 = 20_000.;
/// Ritual and logistical cost (m of road equivalent) of crossing a paired Veil door.
pub const DOOR_PASSAGE_M: f64 = 150_000.;
/// Tobler hiking slope factor (dimensionless, applied to rise/run slope).
pub const TOBLER_SLOPE: f64 = 3.5;
/// Multiplier added to overland edge cost across formed dangerous-country polygons
/// (`1 + DANGER_COST_MULTIPLIER * danger_share`).
pub const DANGER_COST_MULTIPLIER: f64 = 2.0;
/// Graph travel-cost horizon (m) for Era 2 inter-seat trade links and blending.
pub const TRADE_HORIZON_M: f64 = 1_400_000.;
/// Physical planar separation (m) between Era 2 blended entrepôts so one sea corridor
/// yields one primary merchant hub.
pub const ENTREPOT_SPACING_M: f64 = 400_000.;
/// Maximum travel-cost reach (m) and graph hop depth of an Era 2 old power's expansion.
pub const OLD_EMPIRE_REACH_M: f64 = 900_000.;
pub const OLD_EMPIRE_MAX_HOPS: usize = 4;
/// Maximum graph cost (m) from a Veil door end to a founding people for it to qualify as
/// a twin Door Port, and its base activation probability when both sides qualify.
pub const DOOR_REACH_M: f64 = 400_000.;
pub const DOOR_ACTIVATION_PROB: f64 = 0.5;
/// Explicit travel-cost ceiling (m) for Era 3 natural-region realm claims, leaving
/// unclaimed borderlands and wilderness.
pub const REALM_CLAIM_REACH_M: f64 = 700_000.;
/// Area- and seat-scaled rates governing Era 2–4 counts (zero hard caps).
pub const OLD_POWER_SHARE: f64 = 0.25;
pub const CATASTROPHE_SHARE: f64 = 0.35;
pub const SACRED_PER_PEOPLE: f64 = 0.25;
pub const LAND_PER_WONDER_KM2: f64 = 1_000_000.;
/// Folk openness below which a homeland is isolationist and spawns a blended frontier
/// market outside its border.
pub const ISOLATIONIST_OPENNESS: f64 = 0.25;
/// Folk urbanism below which a people without a strong affinity locus may keep a seatless
/// rural homeland.
pub const RURAL_URBANISM: f64 = 0.35;
/// Search radius (m) for matching real upstream catastrophe threats, and distance band (m)
/// for placing refugee successor seats after a ruin.
pub const THREAT_REACH_M: f64 = 250_000.;
pub const REFUGEE_MIN_M: f64 = 80_000.;
pub const REFUGEE_MAX_M: f64 = 250_000.;
/// Maximum buildable ground slope (rise/run) for ordinary towns and mountain holds, and
/// near-tie tolerance broken by keyed `atlas-chance`.
pub const SITE_SLOPE: f64 = 0.25;
pub const MOUNTAIN_HOLD_SLOPE: f64 = 0.45;
pub const SITE_TIE: f64 = 0.05;
/// Role-specific geometric siting drift limits (m).
pub const DOOR_DRIFT_M: f64 = 2_000.;
pub const SPRING_DRIFT_M: f64 = 3_000.;
pub const PASS_DRIFT_M: f64 = 8_000.;
pub const CITY_DRIFT_M: f64 = 18_000.;
/// Maximum snap distance (m) if finer Region coastlines put an inherited World place in
/// water.
pub const REGION_SNAP_M: f64 = 2_000.;
/// Minimum land separation (m) between newly activated Region-scale places and existing
/// places.
pub const REGION_SPACING_M: f64 = 40_000.;
/// Uniform ±15% keyed chance multiplier on candidate scores so seeds vary naturally
/// without overturning strong geographic fits.
pub const SCORE_JITTER: [f64; 2] = [0.85, 1.15];

/// Controls for the world chronicle. Every control moves its stated outcome monotonically.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChronicleControls {
    /// Founding peoples density (0..=1): scales founding peoples and homeland seats.
    pub peoples: f64,
    /// Historical shocks in Era 2 (0..=1): scales old-power conquests, ruins and
    /// refugee/successor towns.
    pub upheaval: f64,
    /// Era 3 contestation (0..=1): probability that genuine rival-border and
    /// dangerous-frontier seams fortify into contested keeps and watch-fortresses.
    pub rivalry: f64,
    /// Era 4 rare non-political world curiosities (0..=1): scales area-based count of
    /// 3-craft retreats, lone mines and notable villages.
    pub wonders: f64,
    /// Authored settlements entering Era 1 as fixed anchors.
    pub requests: Vec<SettlementRequest>,
}
impl Default for ChronicleControls {
    fn default() -> Self {
        Self {
            peoples: 0.5,
            upheaval: 0.5,
            rivalry: 0.5,
            wonders: 0.5,
            requests: vec![],
        }
    }
}
impl ChronicleControls {
    pub fn validate(&self) -> Result<(), String> {
        for (name, v) in [
            ("peoples", self.peoples),
            ("upheaval", self.upheaval),
            ("rivalry", self.rivalry),
            ("wonders", self.wonders),
        ] {
            if !v.is_finite() || !(0. ..=1.).contains(&v) {
                return Err(format!("Chronicle {name} must lie between 0 and 1"));
            }
        }
        Ok(())
    }
}

/// What kind of latent geographic, ecological, resource or magical opportunity a
/// candidate locus represents. Ordered from highest to lowest anchor priority when
/// merging nearby loci on the same landmass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LocusKind {
    Authored,
    VeilDoor,
    Strait,
    RiverMouth,
    RiverConfluence,
    NaturalHarbour,
    Pass,
    CraftConfluence,
    FireVein,
    MineralProvince,
    GreenwoodHeart,
    SaltBasin,
    OasisSpring,
    RegionHeart,
}
impl LocusKind {
    pub fn coastal(self) -> bool {
        matches!(self, Self::Strait | Self::RiverMouth | Self::NaturalHarbour)
    }
    pub fn riverine(self) -> bool {
        matches!(self, Self::RiverMouth | Self::RiverConfluence)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Authored => "authored site",
            Self::VeilDoor => "Veil door",
            Self::Strait => "strait landing",
            Self::RiverMouth => "river mouth",
            Self::RiverConfluence => "river confluence",
            Self::NaturalHarbour => "natural harbour",
            Self::Pass => "mountain pass",
            Self::CraftConfluence => "three-craft confluence",
            Self::FireVein => "Fire vein",
            Self::MineralProvince => "mineral province",
            Self::GreenwoodHeart => "Greenwood heart",
            Self::SaltBasin => "Salt basin",
            Self::OasisSpring => "arid spring",
            Self::RegionHeart => "region valley",
        }
    }
}

/// One upstream geographic/magical/authored cause attached to a locus or activated place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceCause {
    pub kind: String,
    pub feature_id: Option<Id>,
    pub era: Option<Era>,
    pub detail: String,
}

/// A latent opportunity proposed by geography before history runs. Most remain unactivated
/// at World scale and become hooks for Region refinement.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateLocus {
    pub id: Id,
    pub at: Point,
    pub primary: LocusKind,
    /// All locus kinds present at this merged location.
    pub tags: Vec<LocusKind>,
    /// Natural region index holding this locus, if any.
    pub region: Option<u32>,
    /// Landmass index holding this locus (from `Continents::land`), used so merging never
    /// jumps a strait or sea channel.
    pub landmass: Option<u32>,
    /// Whether the locus lies on a landmass smaller than `ISLAND_MAX_KM2`.
    pub island: bool,
    /// Paired locus ID for a `VeilDoor` or `Strait` crossing.
    pub partner: Option<Id>,
    /// Upstream river reach ID if riverine.
    pub reach: Option<Id>,
    /// Commodity carried if a `MineralProvince`.
    pub commodity: Option<Commodity>,
    /// Distinct magic crafts overlapping here (for `CraftConfluence` and folk affinity).
    pub crafts: Vec<Craft>,
    /// Harbour enclosure score (0..=1) or resource/feature prominence (0..=1).
    pub quality: f64,
    /// Upstream feature IDs and reasons behind every tag at this locus.
    pub causes: Vec<PlaceCause>,
    /// Authored request details if `Authored`.
    pub authored: Option<SettlementRequest>,
}

/// How an edge of the sparse locus graph is traversed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EdgeMode {
    Land,
    River,
    Sea,
    Door,
}

/// A directed edge between two candidate loci in [`LocusGraph`].
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub to: u32,
    pub cost_m: f64,
    pub mode: EdgeMode,
}

/// Sparse multimodal travel graph over [`CandidateLocus`] nodes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocusGraph {
    pub adjacency: Vec<Vec<GraphEdge>>,
}

/// Historical era of a chronicle event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Era {
    Homelands,
    ContactAndEmpires,
    LivingRealms,
    Curiosities,
}
impl Era {
    pub fn label(self) -> &'static str {
        match self {
            Self::Homelands => "Era I (Homelands)",
            Self::ContactAndEmpires => "Era II (Contact & Old Powers)",
            Self::LivingRealms => "Era III (Living Realms)",
            Self::Curiosities => "Era IV (Curiosities)",
        }
    }
    pub fn years_ago(self) -> u32 {
        match self {
            Self::Homelands => 1_600,
            Self::ContactAndEmpires => 800,
            Self::LivingRealms => 220,
            Self::Curiosities => 90,
        }
    }
}

/// A founding people in the chronicle, distinct from deep language families and living
/// political realms.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoricPeople {
    pub id: Id,
    pub ancestry: Ancestry,
    pub homeland_region: u32,
    pub seat_locus: Option<Id>,
    /// Deep language family first spoken at this people's homeland (toponymic substrate).
    pub substrate_language: Option<Id>,
    /// Whether this people's homeland lies in a linguistic relict refuge.
    pub relict_refuge: Option<String>,
    /// Cultural openness (0 = isolationist, 1 = cosmopolitan).
    pub openness: f64,
    /// Tendency to concentrate in urban seats (0..=1).
    pub urbanism: f64,
    /// Default political governance leaning.
    pub governance: Governance,
}

/// How a people came to be present at an [`ActivatedPlace`]: separates ruling elites,
/// conquered substrates, merchant quarters, refugees, colonies, and pilgrims from native
/// homelands without coupling downstream processes to graph internals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PresenceOrigin {
    Native,
    RulingElite,
    TradeQuarter,
    Substrate,
    Refugee,
    Colony,
    Pilgrim,
}

/// One typed demographic layer recorded on an [`ActivatedPlace`] by the chronicle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlacePresence {
    pub people: Id,
    pub share: f64,
    pub origin: PresenceOrigin,
}

/// What kind of historical flow or tension an active [`ChronicleCorridor`] carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CorridorKind {
    Trade,
    Imperial,
    Migration,
    Pilgrimage,
    Contested,
}

/// An active historical corridor between two [`ActivatedPlace`]s, summarizing graph flows
/// so downstream processes (`Cultures`, `Economy`, `Realms`, `RegionalWays`) never inspect
/// `LocusGraph` directly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChronicleCorridor {
    pub from: Id,
    pub to: Id,
    pub mode: EdgeMode,
    pub kind: CorridorKind,
    pub volume: f64,
    #[serde(default)]
    pub peoples: Vec<Id>,
    #[serde(default)]
    pub realms: Vec<Id>,
    #[serde(default)]
    pub waypoints: Vec<Point>,
}

/// Political relation recorded between two [`HistoricRealm`]s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PolityRelation {
    Rival,
    Ally,
    Tributary,
    Member,
    SuccessorOf,
}

/// A historical or living realm in the chronicle.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoricRealm {
    pub id: Id,
    pub capital_locus: Id,
    pub founder_people: Id,
    pub governance: Governance,
    /// True for Era 3 living realms; false for Era 2 fallen powers.
    pub living: bool,
    /// Natural region indices claimed within `REALM_CLAIM_REACH_M` (never wall-to-wall).
    pub claimed_regions: Vec<u32>,
    /// Rival living realm IDs sharing contested seams.
    pub rivals: Vec<Id>,
    /// Activated place IDs serving as capital, secondary seats, or league members.
    #[serde(default)]
    pub seats: Vec<Id>,
    /// Typed political relations to other realms (living or fallen predecessors).
    #[serde(default)]
    pub relations: Vec<(Id, PolityRelation)>,
}

/// Qualitative role a place earned in the chronicle (determines its story and typical size,
/// never filtering its World-map visibility).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaceRole {
    Authored,
    HomelandSeat,
    Entrepot,
    FrontierMarket,
    DoorPort,
    ColonialPort,
    SuccessorSeat,
    ContestedKeep,
    WatchFortress,
    SacredSeat,
    Retreat,
    RareMine,
    NotableVillage,
}
impl PlaceRole {
    pub fn to_settlement_role(self) -> SettlementRole {
        match self {
            Self::Authored | Self::HomelandSeat | Self::SuccessorSeat => SettlementRole::Market,
            Self::Entrepot | Self::ColonialPort => SettlementRole::Port,
            Self::FrontierMarket => SettlementRole::Market,
            Self::DoorPort => SettlementRole::DoorPort,
            Self::ContestedKeep | Self::WatchFortress => SettlementRole::Stronghold,
            Self::SacredSeat => SettlementRole::Sanctuary,
            Self::Retreat => SettlementRole::Grove,
            Self::RareMine => SettlementRole::Mining,
            Self::NotableVillage => SettlementRole::Market,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Authored => "authored seat",
            Self::HomelandSeat => "homeland seat",
            Self::Entrepot => "blended entrepôt",
            Self::FrontierMarket => "frontier market",
            Self::DoorPort => "Veil door port",
            Self::ColonialPort => "colonial port",
            Self::SuccessorSeat => "refugee successor",
            Self::ContestedKeep => "contested keep",
            Self::WatchFortress => "watch fortress",
            Self::SacredSeat => "sacred seat",
            Self::Retreat => "arcane retreat",
            Self::RareMine => "rare mine",
            Self::NotableVillage => "notable village",
        }
    }
    /// Whether this role acts as an inter-cultural trade/exchange hub.
    pub fn is_trade_hub(self) -> bool {
        matches!(
            self,
            Self::Entrepot | Self::FrontierMarket | Self::DoorPort | Self::ColonialPort
        )
    }
    /// Whether this role anchors permanent urban infrastructure even among mobile peoples.
    pub fn is_permanent_anchor(self) -> bool {
        matches!(
            self,
            Self::Authored
                | Self::Entrepot
                | Self::ColonialPort
                | Self::DoorPort
                | Self::ContestedKeep
                | Self::WatchFortress
                | Self::RareMine
                | Self::SacredSeat
        )
    }
    /// Whether this role is primarily a defensive or border fortification.
    pub fn is_fortified(self) -> bool {
        matches!(self, Self::ContestedKeep | Self::WatchFortress)
    }
    /// Whether this role is a small, specialized, or curiosity site whose visibility is
    /// decoupled from central-place population scaling.
    pub fn is_non_central(self) -> bool {
        matches!(
            self,
            Self::ContestedKeep
                | Self::WatchFortress
                | Self::Retreat
                | Self::NotableVillage
                | Self::SacredSeat
                | Self::RareMine
        )
    }
}

/// Living condition of an activated place at the end of the chronicle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlaceStatus {
    Living,
    Contested,
    Ruined,
}

/// Concrete geometric qualities observed on the terrain when siting an activated place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SiteQuality {
    ShelteredBay,
    OffFloodplain,
    FloodplainMound,
    DefensibleHeight,
    ColShoulder,
    FirmBank,
    MountainHold,
    CraftHeart,
    VeilThreshold,
    DangerEdge,
    AuthoredAnchor,
}

/// Kind of dated historical beat recorded on a place and in the world chronicle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum EventKind {
    Authored {
        request_id: Id,
    },
    Founded {
        people: Id,
        role: PlaceRole,
    },
    Blended {
        peoples: Vec<Id>,
    },
    DoorLinked {
        partner_place: Id,
        door_id: Option<Id>,
    },
    Conquered {
        by_realm: Id,
        substrate_people: Option<Id>,
    },
    Ruined {
        cause: String,
        threat_id: Option<Id>,
    },
    RefugeeFounded {
        from_ruin: Id,
        people: Id,
    },
    RealmSeat {
        realm: Id,
    },
    Contested {
        realms: Vec<Id>,
    },
    WatchEstablished {
        realm: Id,
        threat_id: Option<Id>,
    },
    SacredFounded {
        people: Option<Id>,
    },
    WonderFounded {
        role: PlaceRole,
    },
    RegionalFounded {
        role: PlaceRole,
    },
}

/// One dated event in the chronicle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChronicleEvent {
    pub era: Era,
    pub years_ago: u32,
    pub place: Id,
    pub kind: EventKind,
    pub summary: String,
}

/// A place activated by the chronicle and shown on the World map regardless of census.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivatedPlace {
    pub id: Id,
    pub locus_id: Id,
    pub at: Point,
    pub primary_role: PlaceRole,
    pub roles: Vec<PlaceRole>,
    pub status: PlaceStatus,
    pub founded_era: Era,
    /// Primary living or founding people ID, if any.
    pub primary_people: Option<Id>,
    /// All peoples blended or layered here (summary list mirrored from `presence`).
    pub peoples: Vec<Id>,
    /// Typed demographic layers (shares summing to 1.0 + historical origin).
    #[serde(default)]
    pub presence: Vec<PlacePresence>,
    /// Deep language family substrate (toponymy).
    pub substrate_language: Option<Id>,
    /// Living realm holding or contesting this place.
    pub realm: Option<Id>,
    /// Rival realms contesting this place (non-empty for `ContestedKeep`).
    pub rivals: Vec<Id>,
    /// Whether an author pinned this place (protected from random catastrophe ruin).
    pub pinned: bool,
    /// Authored name if supplied.
    pub name: Option<String>,
    /// Authored census override if supplied.
    pub requested_census: Option<u64>,
    /// Authored envelope override if supplied.
    pub requested_envelope: Option<Geometry>,
    /// Local terrain qualities recorded during geometric siting.
    pub site_qualities: Vec<SiteQuality>,
    /// Structured upstream causes with feature IDs.
    pub causes: Vec<PlaceCause>,
    /// Ordered era-by-era historical beats for this place.
    pub events: Vec<ChronicleEvent>,
    /// Graph centrality (number of Era 2 inter-seat shortest paths crossing this node).
    pub centrality: u32,
}
impl ActivatedPlace {
    /// Whether any role on this place acts as a trade/exchange hub.
    pub fn is_trade_hub(&self) -> bool {
        self.primary_role.is_trade_hub() || self.roles.iter().any(|r| r.is_trade_hub())
    }
    /// Whether any role on this place anchors permanent built infrastructure even in
    /// mobile-culture lands.
    pub fn is_permanent_anchor(&self) -> bool {
        self.primary_role.is_permanent_anchor()
            || self.roles.iter().any(|r| r.is_permanent_anchor())
    }
    /// Whether any role on this place is fortified.
    pub fn is_fortified(&self) -> bool {
        self.primary_role.is_fortified() || self.roles.iter().any(|r| r.is_fortified())
    }
    /// Whether this place holds a demographic layer of `origin`.
    pub fn has_origin(&self, origin: PresenceOrigin) -> bool {
        self.presence.iter().any(|p| p.origin == origin)
    }
    /// Typed demographic presence layers, falling back to equal-weight entries from
    /// `peoples` if a minimal constructed fixture left `presence` empty.
    pub fn effective_presence(&self) -> Vec<PlacePresence> {
        if !self.presence.is_empty() {
            return self.presence.clone();
        }
        if self.peoples.is_empty() {
            return vec![];
        }
        let share = 1. / self.peoples.len() as f64;
        self.peoples
            .iter()
            .enumerate()
            .map(|(i, &people)| PlacePresence {
                people,
                share,
                origin: if i == 0 && self.primary_people == Some(people) {
                    PresenceOrigin::Native
                } else {
                    PresenceOrigin::TradeQuarter
                },
            })
            .collect()
    }
}

/// Shared, immutable civilization chronicle for a world, inherited verbatim by Regions.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorldChronicle {
    pub habitable_land_km2: f64,
    pub loci: Vec<CandidateLocus>,
    pub graph: LocusGraph,
    pub peoples: Vec<HistoricPeople>,
    pub realms: Vec<HistoricRealm>,
    pub places: Vec<ActivatedPlace>,
    /// Active historical corridors connecting activated places (trade, imperial, migration,
    /// pilgrimage, contested seams).
    #[serde(default)]
    pub corridors: Vec<ChronicleCorridor>,
    pub events: Vec<ChronicleEvent>,
    #[serde(default)]
    pub notices: BTreeMap<Id, String>,
}

/// Upstream published products read by `world-chronicle` (strictly off the station lattice).
pub struct ChronicleInputs<'a> {
    pub kernel: &'a dyn SpatialKernel,
    pub frame: Bounds,
    pub wrap: Option<f64>,
    pub continents: &'a Continents,
    pub natural: &'a NaturalRegions,
    pub water: &'a WaterNetwork,
    pub resources: &'a Resources,
    pub wildlife: &'a Wildlife,
    pub magic: &'a Magic<'a>,
    pub families: Option<&'a LanguageFamilies>,
    pub height: &'a dyn Fn(Point) -> Result<f64, String>,
}

impl WorldChronicle {
    /// Generate a world chronicle, or inherit the parent world's chronicle unchanged when
    /// refining a Region (matching `WorldPast::draw`).
    pub fn generate(
        inputs: &ChronicleInputs<'_>,
        lineage: Lineage,
        seed: u64,
        controls: &ChronicleControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        controls.validate()?;
        if let Some(parent) = parent {
            return Ok(parent.clone());
        }
        let chance = Chance::for_seed(seed, "world chronicle").about(&lineage.area.to_bytes());
        let extracted = loci::extract(inputs, lineage, controls)?;
        let graph = graph::build(inputs, &extracted.loci)?;
        let mut chronicle = eras::run(
            inputs,
            lineage,
            &chance,
            controls,
            extracted.habitable_land_km2,
            extracted.loci,
            graph,
            extracted.notices,
        )?;
        siting::site_places(inputs, &chance, &mut chronicle)?;
        Ok(chronicle)
    }

    /// Active corridors connected to `place`.
    pub fn corridors_touching(&self, place: Id) -> impl Iterator<Item = &ChronicleCorridor> {
        self.corridors
            .iter()
            .filter(move |c| c.from == place || c.to == place)
    }

    /// Format a compact, human-readable ~40-line summary of the world's chronicle.
    pub fn summary(&self) -> String {
        summary::format(self)
    }
}

/// Planar distance between two points, respecting horizontal world wrap if present.
pub(crate) fn dist_m(a: Point, b: Point, wrap: Option<f64>) -> f64 {
    let mut dx = b[0] - a[0];
    if let Some(w) = wrap {
        if w > 0. {
            dx -= (dx / w).round() * w;
        }
    }
    dx.hypot(b[1] - a[1])
}

/// Helper building a point geometry.
pub(crate) fn geom_point(p: Point) -> Geometry {
    Geometry::Point {
        coordinates: Position::XY(p),
    }
}
