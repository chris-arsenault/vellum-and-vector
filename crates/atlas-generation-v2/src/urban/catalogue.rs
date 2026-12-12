//! Declarative catalogue of urban-native kinds: civic orders, economic roles, social
//! characters, district traits, city-founded major works, and district hotspot POIs.
//!
//! Keeps facts and their weights separated from `urban/program.rs` and
//! `urban/character.rs`. Regional [`crate::civilization::PlaceKind`] facts stay in
//! [`crate::civilization::catalogues::places::PLACE_KINDS`] (single source of truth).
use super::{
    CityCharter, CityCraft, DistrictProgram, DistrictTrait, EconomicRole, ProgramControls,
    SocialCharacter, UrbanGround,
};
use crate::{
    civilization::{
        catalogues::places::{CompoundFootprint, UrbanSitePreference},
        chronicle::EventKind,
        Governance, Livelihood, PlaceKind, Settlement, SettlementRole, Trade,
    },
    crafts::Craft,
};
use atlas_catalogue::{
    level, scaled, Added, Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Level,
    Scaled, Span, Weighed,
};
use atlas_materials::CraftFacts;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Reference walkable ward reach (m) for a mid-sized city of [`REF_CITY_RADIUS_M`].
pub const BASE_WARD_REACH_M: f64 = 680.;
/// Equivalent circular radius (m) of a reference ~8 km² mid-sized city body.
pub const REF_CITY_RADIUS_M: f64 = 1_600.;
/// Sub-linear exponent so larger capitals grow both more districts and wider wards.
pub const WARD_REACH_EXP: f64 = 0.65;
/// Lower bound on ward reach (m) so small cities avoid micro-slivers.
pub const MIN_WARD_REACH_M: f64 = 450.;
/// Upper bound on ward reach (m) so megacities still break into navigable wards.
pub const MAX_WARD_REACH_M: f64 = 1_800.;
/// Base weight for a city practising no city-wide magic craft when local media exist.
pub const NONE_CRAFT_WEIGHT: f64 = 1.4;
/// Low-odds share of newly founded major works still under construction.
pub const UNDER_CONSTRUCTION_SHARE: f64 = 0.08;
/// Low-odds share of newly founded major works fallen into ruin.
pub const RUINED_WORK_SHARE: f64 = 0.05;
/// Maximum share of a city's dry body a single major work reservation may claim.
pub const MAX_WORK_BODY_SHARE: f64 = 0.025;

// --- City layout physical constants (`city-layout`) ---

/// Corridor half-width (m) along incoming regional highways that accelerates organic urban sprawl.
pub const BODY_ROAD_CORRIDOR_M: f64 = 260.;
/// Relative front pace boost along incoming highways compared to ordinary open ground.
pub const BODY_ROAD_BOOST: f64 = 1.75;
/// Relative front pace boost along sheltered riverbanks and coasts.
pub const BODY_WATER_BOOST: f64 = 1.45;
/// Quadratic slope drag slowing urban growth up hillsides.
pub const BODY_SLOPE_DRAG: f64 = 10.0;
/// Grade above which terrain effectively halts urban expansion (cliffs/escarpments).
pub const BODY_STEEP_BAR_GRADE: f64 = 0.85;
/// Spatial pace noise strength for organic non-circular city body growth.
pub const BODY_PACE_STRENGTH: f64 = 0.62;
/// Edge warp amplitude as a fraction of equivalent city radius.
pub const BODY_WARP_FRACTION: f64 = 0.13;
/// Maximum geometric reach multiple of equivalent radius for budgeted city body growth.
pub const BODY_MAX_EXTENT_MULT: f64 = 2.4;

/// Step length (m) along walked city fortification rims.
pub const WALL_STEP_M: f64 = 75.;
/// Minimum share of built city area a walked wall circuit/arc must shelter to survive.
pub const WALL_MIN_SHELTER_SHARE: f64 = 0.01;
/// Slope grade treated as a natural cliff face where walked walls terminate cleanly.
pub const WALL_STEEP_CLIFF_GRADE: f64 = 0.24;
/// Spatial noise wavelength (m) for historically worn/quarried gaps in older inner walls.
pub const WALL_OLD_WEAR_SCALE_M: f64 = 280.;
/// Density/population multiplier inside standing walled enclosures relative to unwalled outskirts.
pub const WALL_SHELTER_DENSITY_BOOST: f64 = 1.38;

/// Lateral curve amplitude (fraction of corridor span) for organic principal thoroughfares.
pub const WAY_CURVE_AMPLITUDE_SHARE: f64 = 0.14;
/// Grade above which principal thoroughfares bend along contours/switchbacks.
pub const WAY_SWITCHBACK_GRADE: f64 = 0.11;
/// Minimum separation share of `road_grain_m` below which parallel non-trunk shortcuts are suppressed.
pub const WAY_PARALLEL_SUPPRESS_SHARE: f64 = 0.55;

/// Orthogonal city-wide governance and spatial posture (never an economic role).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum CivicOrder {
    PrincelySeat,
    CouncilOfElders,
    Autocracy,
    SlaveHolding,
    Freehold,
    Democracy,
    MerchantCouncil,
    Theocracy,
}
impl CivicOrder {
    pub const ALL: [Self; 8] = [
        Self::PrincelySeat,
        Self::CouncilOfElders,
        Self::Autocracy,
        Self::SlaveHolding,
        Self::Freehold,
        Self::Democracy,
        Self::MerchantCouncil,
        Self::Theocracy,
    ];
}

/// Spatial posture of a [`CivicOrder`], consumed downstream without enum dispatch.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OrderPosture {
    /// Propensity to wall and fortify urban ground (0..=1).
    pub fortification: f64,
    /// Preference for planned, straighter layouts over organic lanes (0..=1).
    pub planned_order: f64,
    /// Strength of residential sorting by standing/wealth (0..=1).
    pub standing_segregation: f64,
    /// Evenness of wealth across households (0 = stark disparity, 1 = broad commons).
    pub wealth_spread: f64,
    /// Strength of European-style mixed-use commerce and housing (0..=1).
    pub use_mixing: f64,
    /// Tendency to draw inner walls tightly around a ruling citadel core (0..=1).
    pub citadel_focus: f64,
}

/// Additive demand deltas declared per role, social character, or trait.
#[derive(Clone, Copy, Debug, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DemandDelta {
    pub housing: f64,
    pub work: f64,
    pub trade: f64,
    pub civic: f64,
    pub green: f64,
    pub access: f64,
    pub density: f64,
    pub permeability: f64,
}
impl DemandDelta {
    pub const ZERO: Self = Self {
        housing: 0.,
        work: 0.,
        trade: 0.,
        civic: 0.,
        green: 0.,
        access: 0.,
        density: 0.,
        permeability: 0.,
    };
}

/// A mark in a settlement's chronicle that a civic order answers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ChronicleMark {
    /// The settlement was a realm's seat.
    RealmSeat,
    /// The settlement was conquered.
    Conquered,
    /// A sacred place was founded there.
    SacredFounded,
    /// Peoples blended there.
    Blended,
}

/// One [`CivicOrder`] of [`CIVIC_ORDERS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CivicOrderFacts {
    #[serde(flatten)]
    pub entry: Entry<CivicOrder>,
    pub posture: OrderPosture,
    /// Upstream `Cultures` governance kinds that strongly favour this civic order.
    pub governance_affinity: &'static [Governance],
    /// Settlement roles that add affinity for this civic order.
    pub role_affinity: &'static [SettlementRole],
    /// Prosperity weight (`+` favours wealthy cities, `-` favours leaner sites).
    pub prosperity_bias: f64,
    /// The chronicle mark that draws a city toward this order, and what it adds to the
    /// order's weight where the city's chronicle holds it.
    pub chronicle_affinity: Option<Added<ChronicleMark>>,
    /// Multipliers on the weight of each social character its districts draw; one where
    /// a character is not named.
    pub social_weights: &'static [Scaled<SocialCharacter>],
}
impl CivicOrderFacts {
    /// The multiplier this order sets on districts drawing `social`.
    pub fn social_weight(&self, social: SocialCharacter) -> f64 {
        scaled(self.social_weights, &social)
    }
}
/// What a city brings to the choice of its civic order.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CivicGround {
    /// Share of the city's people living under each governance tradition, nought to one; a
    /// tradition none of its people keep is left out.
    pub governance: Vec<Level<Governance>>,
    /// The city's principal role in its region.
    pub role: SettlementRole,
    /// The further roles the city serves in its region.
    pub functions: Vec<SettlementRole>,
    /// The marks the city's chronicle holds.
    pub marks: Vec<ChronicleMark>,
    /// The city's prosperity, nought to one: its livelihood's, or its development where it
    /// has no livelihood.
    pub prosperity: f64,
}
impl CivicGround {
    /// The ground of settlement `s`, whose people live under `governance` in these shares.
    pub fn new(
        s: &Settlement,
        governance: &BTreeMap<Governance, f64>,
        livelihood: Option<&Livelihood>,
    ) -> Self {
        let marks = s
            .chronicle
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::RealmSeat { .. } => Some(ChronicleMark::RealmSeat),
                EventKind::SacredFounded { .. } => Some(ChronicleMark::SacredFounded),
                EventKind::Conquered { .. } => Some(ChronicleMark::Conquered),
                EventKind::Blended { .. } => Some(ChronicleMark::Blended),
                _ => None,
            })
            .collect();
        Self {
            governance: governance
                .iter()
                .map(|(kind, share)| Level::new(*kind, *share))
                .collect(),
            role: s.role,
            functions: s.functions.clone(),
            marks,
            prosperity: livelihood.map_or(s.development, |e| e.prosperity),
        }
    }
}
impl Inputs for CivicGround {
    fn typical() -> Self {
        Self {
            governance: vec![
                Level::new(Governance::Council, 0.6),
                Level::new(Governance::Kingship, 0.4),
            ],
            role: SettlementRole::Market,
            functions: Vec::new(),
            marks: Vec::new(),
            prosperity: 0.5,
        }
    }
}
/// Weight of every civic order before a city's traditions, roles, chronicle and
/// prosperity draw it.
const CIVIC_BASE_WEIGHT: f64 = 0.08;
/// Added weight per unit share of the city's people living under a governance tradition
/// the order favours.
const CIVIC_GOVERNANCE_WEIGHT: f64 = 3.6;
/// Added weight where the city's role or one of its functions is one the order favours.
const CIVIC_ROLE_WEIGHT: f64 = 0.75;
/// Added weight per unit of the city's prosperity times the order's prosperity bias,
/// where that product is above nought.
const CIVIC_PROSPERITY_WEIGHT: f64 = 0.45;

impl Weighed<CivicGround> for CivicOrderFacts {
    fn weight(&self, g: &CivicGround) -> f64 {
        let governance: f64 = self
            .governance_affinity
            .iter()
            .map(|k| level(&g.governance, k))
            .sum();
        let role = f64::from(
            self.role_affinity.contains(&g.role)
                || g.functions.iter().any(|f| self.role_affinity.contains(f)),
        );
        let chronicle = self
            .chronicle_affinity
            .filter(|a| g.marks.contains(&a.key))
            .map_or(0., |a| a.add);
        let prosperity = (g.prosperity * self.prosperity_bias).max(0.) * CIVIC_PROSPERITY_WEIGHT;
        CIVIC_BASE_WEIGHT
            + CIVIC_GOVERNANCE_WEIGHT * governance
            + CIVIC_ROLE_WEIGHT * role
            + chronicle
            + prosperity
    }
}
impl CatalogueItem for CivicOrderFacts {
    type Key = CivicOrder;
    fn entry(&self) -> &Entry<CivicOrder> {
        &self.entry
    }
}
impl CatalogueKey for CivicOrder {
    type Item = CivicOrderFacts;
    fn catalogue() -> &'static Catalogue<CivicOrderFacts> {
        &CIVIC_ORDERS
    }
}
impl Closed for CivicOrder {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

use SocialCharacter::{Estates, FreeCommons, Guild, Newcomers, Tenements};

pub static CIVIC_ORDERS: Catalogue<CivicOrderFacts> = Catalogue {
    id: "civic-order",
    name: "Civic orders",
    about: "How a city is governed, apart from how it earns its living: the posture it takes \
            on walls, planning and standing, and the traditions and histories that lead to it.",
    items: &[
        CivicOrderFacts {
            entry: Entry::new(CivicOrder::PrincelySeat, "Princely seat"),
            posture: OrderPosture {
                fortification: 0.85,
                planned_order: 0.65,
                standing_segregation: 0.82,
                wealth_spread: 0.30,
                use_mixing: 0.55,
                citadel_focus: 0.88,
            },
            governance_affinity: &[Governance::Kingship],
            role_affinity: &[SettlementRole::Stronghold],
            prosperity_bias: 0.6,
            chronicle_affinity: Some(Added::new(ChronicleMark::RealmSeat, 0.85)),
            social_weights: &[
                Scaled::new(Tenements, 1.0),
                Scaled::new(Estates, 1.9),
                Scaled::new(Guild, 1.0),
                Scaled::new(Newcomers, 0.9),
                Scaled::new(FreeCommons, 0.5),
            ],
        },
        CivicOrderFacts {
            entry: Entry::new(CivicOrder::CouncilOfElders, "Council of elders"),
            posture: OrderPosture {
                fortification: 0.58,
                planned_order: 0.42,
                standing_segregation: 0.55,
                wealth_spread: 0.58,
                use_mixing: 0.72,
                citadel_focus: 0.40,
            },
            governance_affinity: &[Governance::Council, Governance::Clans],
            role_affinity: &[SettlementRole::Farming, SettlementRole::Herding],
            prosperity_bias: 0.1,
            chronicle_affinity: None,
            social_weights: &[
                Scaled::new(Tenements, 0.9),
                Scaled::new(Estates, 1.1),
                Scaled::new(Guild, 1.3),
                Scaled::new(Newcomers, 0.7),
                Scaled::new(FreeCommons, 1.2),
            ],
        },
        CivicOrderFacts {
            entry: Entry::new(CivicOrder::Autocracy, "Autocracy"),
            posture: OrderPosture {
                fortification: 0.92,
                planned_order: 0.78,
                standing_segregation: 0.85,
                wealth_spread: 0.22,
                use_mixing: 0.48,
                citadel_focus: 0.94,
            },
            governance_affinity: &[Governance::Kingship, Governance::Khanate],
            role_affinity: &[SettlementRole::Stronghold, SettlementRole::Pass],
            prosperity_bias: 0.2,
            chronicle_affinity: Some(Added::new(ChronicleMark::Conquered, 0.60)),
            social_weights: &[
                Scaled::new(Tenements, 1.5),
                Scaled::new(Estates, 1.7),
                Scaled::new(Guild, 0.8),
                Scaled::new(Newcomers, 1.0),
                Scaled::new(FreeCommons, 0.35),
            ],
        },
        CivicOrderFacts {
            entry: Entry::new(CivicOrder::SlaveHolding, "Slave-holding"),
            posture: OrderPosture {
                fortification: 0.76,
                planned_order: 0.52,
                standing_segregation: 0.95,
                wealth_spread: 0.12,
                use_mixing: 0.40,
                citadel_focus: 0.72,
            },
            governance_affinity: &[Governance::Khanate, Governance::Kingship],
            role_affinity: &[SettlementRole::Mining, SettlementRole::Port],
            prosperity_bias: 0.4,
            chronicle_affinity: None,
            social_weights: &[
                Scaled::new(Tenements, 2.0),
                Scaled::new(Estates, 2.1),
                Scaled::new(Guild, 0.7),
                Scaled::new(Newcomers, 1.3),
                Scaled::new(FreeCommons, 0.2),
            ],
        },
        CivicOrderFacts {
            entry: Entry::new(CivicOrder::Freehold, "Freehold"),
            posture: OrderPosture {
                fortification: 0.45,
                planned_order: 0.35,
                standing_segregation: 0.28,
                wealth_spread: 0.82,
                use_mixing: 0.84,
                citadel_focus: 0.20,
            },
            governance_affinity: &[Governance::Council, Governance::Clans],
            role_affinity: &[SettlementRole::Crossing, SettlementRole::RiverPort],
            prosperity_bias: 0.0,
            chronicle_affinity: None,
            social_weights: &[
                Scaled::new(Tenements, 0.8),
                Scaled::new(Estates, 0.6),
                Scaled::new(Guild, 1.4),
                Scaled::new(Newcomers, 1.2),
                Scaled::new(FreeCommons, 1.8),
            ],
        },
        CivicOrderFacts {
            entry: Entry::new(CivicOrder::Democracy, "Democracy"),
            posture: OrderPosture {
                fortification: 0.52,
                planned_order: 0.50,
                standing_segregation: 0.25,
                wealth_spread: 0.85,
                use_mixing: 0.86,
                citadel_focus: 0.25,
            },
            governance_affinity: &[Governance::Council],
            role_affinity: &[SettlementRole::Market, SettlementRole::Port],
            prosperity_bias: 0.3,
            chronicle_affinity: None,
            social_weights: &[
                Scaled::new(Tenements, 0.9),
                Scaled::new(Estates, 0.7),
                Scaled::new(Guild, 1.5),
                Scaled::new(Newcomers, 1.3),
                Scaled::new(FreeCommons, 1.9),
            ],
        },
        CivicOrderFacts {
            entry: Entry::new(CivicOrder::MerchantCouncil, "Merchant council"),
            posture: OrderPosture {
                fortification: 0.64,
                planned_order: 0.58,
                standing_segregation: 0.62,
                wealth_spread: 0.48,
                use_mixing: 0.80,
                citadel_focus: 0.45,
            },
            governance_affinity: &[Governance::Merchants],
            role_affinity: &[
                SettlementRole::Market,
                SettlementRole::Port,
                SettlementRole::RiverPort,
            ],
            prosperity_bias: 0.9,
            chronicle_affinity: Some(Added::new(ChronicleMark::Blended, 0.60)),
            social_weights: &[
                Scaled::new(Tenements, 1.0),
                Scaled::new(Estates, 1.4),
                Scaled::new(Guild, 1.8),
                Scaled::new(Newcomers, 1.5),
                Scaled::new(FreeCommons, 0.8),
            ],
        },
        CivicOrderFacts {
            entry: Entry::new(CivicOrder::Theocracy, "Theocracy"),
            posture: OrderPosture {
                fortification: 0.70,
                planned_order: 0.72,
                standing_segregation: 0.70,
                wealth_spread: 0.45,
                use_mixing: 0.58,
                citadel_focus: 0.75,
            },
            governance_affinity: &[Governance::Temple],
            role_affinity: &[SettlementRole::Sanctuary, SettlementRole::OathCourt],
            prosperity_bias: 0.3,
            chronicle_affinity: Some(Added::new(ChronicleMark::SacredFounded, 0.90)),
            social_weights: &[
                Scaled::new(Tenements, 1.1),
                Scaled::new(Estates, 1.3),
                Scaled::new(Guild, 1.3),
                Scaled::new(Newcomers, 0.8),
                Scaled::new(FreeCommons, 0.7),
            ],
        },
    ],
};

/// The crafts open to a city, each weighed by its economy, tradition and local media.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpenCrafts {
    /// The weight each open craft is drawn by, on the scale of [`NONE_CRAFT_WEIGHT`] that
    /// practising none is drawn by beside them; a craft not open to the city is left out.
    pub crafts: Vec<Level<Craft>>,
}
impl OpenCrafts {
    /// The crafts open to a city, from each practice and the weight it is drawn by.
    pub fn new(scored: &[(CityCraft, f64)]) -> Self {
        Self {
            crafts: scored
                .iter()
                .map(|(practice, weight)| Level::new(practice.craft, *weight))
                .collect(),
        }
    }
    pub fn total(&self) -> f64 {
        self.crafts.iter().map(|c| c.level).sum()
    }
}
impl Inputs for OpenCrafts {
    fn typical() -> Self {
        Self {
            crafts: vec![Level::new(Craft::Fire, 1.8), Level::new(Craft::Salt, 0.6)],
        }
    }
}
impl Weighed<OpenCrafts> for CraftFacts {
    fn weight(&self, open: &OpenCrafts) -> f64 {
        level(&open.crafts, &self.entry.key)
    }
}

/// What a district's site and city bring to the choice of its economic role and social
/// character.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DistrictGround {
    /// Closeness to the regional ways arriving at the city, nought to one.
    pub arrivals: f64,
    /// Whether the city trades in craft goods, ore or timber.
    pub industrial: bool,
    /// Whether the city trades in fish, grain or livestock.
    pub food: bool,
    /// Whether the city is a sea or river port.
    pub port: bool,
    /// How far downwind of the city core the district lies, nought to one.
    pub downwind: f64,
    /// How far upwind of the city core the district lies, nought to one.
    pub upwind: f64,
    /// The city's prosperity, nought to one: its livelihood's, or its development where it
    /// has no livelihood.
    pub wealth: f64,
    /// The city's development, nought to one.
    pub development: f64,
    /// Share of the city's people outside its largest people, nought to one.
    pub contact: f64,
    /// The city's density control, nought to one.
    pub density: f64,
    /// The city's civic order, whose social weights scale each social character's draw.
    pub civic_order: CivicOrder,
    /// Evenness of wealth under the city's charter, nought (stark disparity) to one
    /// (broad commons).
    pub wealth_spread: f64,
    /// Flooding and wetland share of the district's ground, nought to one.
    pub wetness: f64,
    /// Soil depth of the district's ground, in metres.
    pub soil_depth_m: f64,
    /// Soil fertility of the district's ground, nought to one.
    pub fertility: f64,
    /// Topographic wind shelter of the district's ground, nought (exposed) to one
    /// (sheltered).
    pub wind_shelter: f64,
    /// Geological and magical hazard of the district's ground, nought to one.
    pub hazard: f64,
    /// Woody canopy closure of the district's ground, nought to one.
    pub woodland: f64,
    /// The economic role of each district the city has placed so far, one entry per
    /// district; a role taken again is drawn away from.
    pub earlier_roles: Vec<EconomicRole>,
    /// The social character of each district the city has placed so far, one entry per
    /// district; a character taken again is drawn away from.
    pub earlier_characters: Vec<SocialCharacter>,
    /// The city's diversity control, nought to one: how strongly a choice earlier districts
    /// took is drawn away from.
    pub diversity: f64,
}
impl DistrictGround {
    /// The ground of a district of settlement `s` on `ground`, `arrivals` close to the
    /// regional ways and lying `wind_alignment` along the prevailing wind from the city
    /// core (one downwind, less one upwind), after the city's `previous` districts.
    #[expect(
        clippy::too_many_arguments,
        reason = "A district's draw reads its ground, settlement, livelihood, charter, controls and earlier districts, and two measures of its site"
    )]
    pub fn new(
        ground: &UrbanGround,
        s: &Settlement,
        livelihood: Option<&Livelihood>,
        charter: &CityCharter,
        c: &ProgramControls,
        previous: &[DistrictProgram],
        arrivals: f64,
        wind_alignment: f64,
    ) -> Self {
        let trade = livelihood.map(|e| e.trade);
        let contact = 1.
            - s.community
                .peoples
                .iter()
                .map(|(_, share)| *share)
                .fold(0., f64::max);
        let earlier = move || previous.iter().filter(move |d| d.settlement == s.id);
        Self {
            arrivals,
            industrial: matches!(trade, Some(Trade::Craft | Trade::Ore | Trade::Timber)),
            food: matches!(trade, Some(Trade::Fish | Trade::Grain | Trade::Livestock)),
            port: matches!(s.role, SettlementRole::Port | SettlementRole::RiverPort),
            downwind: wind_alignment.max(0.0),
            upwind: (-wind_alignment).max(0.0),
            wealth: livelihood.map_or(s.development, |e| e.prosperity),
            development: s.development,
            contact,
            density: c.density,
            civic_order: charter.civic_order,
            wealth_spread: charter.posture.wealth_spread,
            wetness: ground.wetness,
            soil_depth_m: ground.soil_depth_m,
            fertility: ground.fertility,
            wind_shelter: ground.wind_shelter,
            hazard: ground.hazard,
            woodland: ground.woodland,
            earlier_roles: earlier().map(|d| d.role).collect(),
            earlier_characters: earlier().map(|d| d.social).collect(),
            diversity: c.diversity,
        }
    }
    /// How strongly a choice made by `n` earlier districts is drawn away from.
    fn repeated(&self, n: usize) -> f64 {
        1. + n as f64 * (REPEAT_PULL + REPEAT_DIVERSITY_PULL * self.diversity)
    }
}
impl Inputs for DistrictGround {
    fn typical() -> Self {
        let ground = UrbanGround::default();
        let controls = ProgramControls::default();
        let civic_order = CivicOrder::CouncilOfElders;
        Self {
            arrivals: 0.4,
            industrial: false,
            food: false,
            port: false,
            downwind: 0.,
            upwind: 0.,
            wealth: 0.5,
            development: 0.5,
            contact: 0.2,
            density: controls.density,
            civic_order,
            wealth_spread: civic_order.item().posture.wealth_spread,
            wetness: ground.wetness,
            soil_depth_m: ground.soil_depth_m,
            fertility: ground.fertility,
            wind_shelter: ground.wind_shelter,
            hazard: ground.hazard,
            woodland: ground.woodland,
            earlier_roles: Vec::new(),
            earlier_characters: Vec::new(),
            diversity: controls.diversity,
        }
    }
}
/// How far each earlier district of the city that took the same role or character draws
/// a district away from it, at nought diversity: the weight is divided by one plus this
/// for each such district.
const REPEAT_PULL: f64 = 0.4;
/// What each unit of the city's diversity control adds to [`REPEAT_PULL`].
const REPEAT_DIVERSITY_PULL: f64 = 5.;
/// The least an economic role weighs before earlier districts draw it away.
const ECONOMIC_ROLE_LEAST: f64 = 0.05;
/// The least a social character weighs, after its civic order's multiplier and before
/// earlier districts draw it away.
const SOCIAL_CHARACTER_LEAST: f64 = 0.02;

/// What draws a district to an economic role or a social character: `base`, plus each
/// term's `per_unit` for each unit of its measure, taken in order, and held at no less
/// than `least` where it is set.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DistrictDraw {
    /// The draw before any measure of the district.
    pub base: f64,
    /// What each measure of the district adds to the draw.
    pub terms: &'static [DistrictTerm],
    /// The least the draw falls to, where it is held up before anything scales it.
    pub least: Option<f64>,
}
impl DistrictDraw {
    fn on(&self, d: &DistrictGround) -> f64 {
        let drawn = self
            .terms
            .iter()
            .fold(self.base, |sum, t| sum + t.per_unit * t.measure.of(d));
        self.least.map_or(drawn, |least| drawn.max(least))
    }
}
/// What one measure of a district adds to a draw for each unit of it; a negative
/// `per_unit` draws away.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DistrictTerm {
    /// The measure of the district the term reads.
    pub measure: DistrictMeasure,
    /// What the term adds to the draw for each unit of its measure, in the measure's own
    /// unit.
    pub per_unit: f64,
}
impl DistrictTerm {
    pub const fn new(measure: DistrictMeasure, per_unit: f64) -> Self {
        Self { measure, per_unit }
    }
}
/// A measure of a district's site and city that draws its role or character, read from
/// its [`DistrictGround`].
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum DistrictMeasure {
    /// Closeness to the regional ways arriving at the city, nought to one.
    Arrivals,
    /// One where the city trades in craft goods, ore or timber; nought otherwise.
    Industrial,
    /// One where the city trades in fish, grain or livestock; nought otherwise.
    Food,
    /// One where the city is a sea or river port; nought otherwise.
    Port,
    /// How far downwind of the city core the district lies, nought to one.
    Downwind,
    /// How far upwind of the city core the district lies, nought to one.
    Upwind,
    /// The city's prosperity, nought to one.
    Wealth,
    /// One less the city's prosperity.
    Poverty,
    /// The city's development, nought to one.
    Development,
    /// Share of the city's people outside its largest people, nought to one.
    Contact,
    /// The city's density control, nought to one.
    Density,
    /// Evenness of wealth under the city's charter, nought to one.
    WealthSpread,
    /// Flooding and wetland share of the ground, nought to one.
    Wetness,
    /// One less the ground's wetness.
    Dryness,
    /// How far the ground's soil is shallower than `below_m`, in metres; nought where it
    /// is deeper.
    #[serde(rename_all = "camelCase")]
    ShallowSoil {
        /// The soil depth, in metres, below which ground counts as shallow.
        below_m: f64,
    },
    /// Soil fertility of the ground, nought to one.
    Fertility,
    /// Topographic wind shelter of the ground, nought to one.
    WindShelter,
    /// Geological and magical hazard of the ground, nought to one.
    Hazard,
    /// Woody canopy closure of the ground, nought to one.
    Woodland,
}
impl DistrictMeasure {
    fn of(self, d: &DistrictGround) -> f64 {
        match self {
            Self::Arrivals => d.arrivals,
            Self::Industrial => f64::from(d.industrial),
            Self::Food => f64::from(d.food),
            Self::Port => f64::from(d.port),
            Self::Downwind => d.downwind,
            Self::Upwind => d.upwind,
            Self::Wealth => d.wealth,
            Self::Poverty => 1. - d.wealth,
            Self::Development => d.development,
            Self::Contact => d.contact,
            Self::Density => d.density,
            Self::WealthSpread => d.wealth_spread,
            Self::Wetness => d.wetness,
            Self::Dryness => 1. - d.wetness,
            Self::ShallowSoil { below_m } => (below_m - d.soil_depth_m).max(0.),
            Self::Fertility => d.fertility,
            Self::WindShelter => d.wind_shelter,
            Self::Hazard => d.hazard,
            Self::Woodland => d.woodland,
        }
    }
}

/// One [`EconomicRole`] of [`ECONOMIC_ROLES`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EconomicRoleFacts {
    #[serde(flatten)]
    pub entry: Entry<EconomicRole>,
    pub delta: DemandDelta,
    /// What draws a district to the role.
    pub draw: DistrictDraw,
}
/// Economic roles are grounded in economy, transport, role, soils and prevailing wind
/// (smoky workshops downwind; provision on fertile soil), never in the civic order.
impl Weighed<DistrictGround> for EconomicRoleFacts {
    fn weight(&self, d: &DistrictGround) -> f64 {
        let earlier = d.earlier_roles.iter().filter(|r| **r == self.entry.key);
        self.draw.on(d).max(ECONOMIC_ROLE_LEAST) / d.repeated(earlier.count())
    }
}
impl CatalogueItem for EconomicRoleFacts {
    type Key = EconomicRole;
    fn entry(&self) -> &Entry<EconomicRole> {
        &self.entry
    }
}
impl CatalogueKey for EconomicRole {
    type Item = EconomicRoleFacts;
    fn catalogue() -> &'static Catalogue<EconomicRoleFacts> {
        &ECONOMIC_ROLES
    }
}
impl Closed for EconomicRole {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

pub static ECONOMIC_ROLES: Catalogue<EconomicRoleFacts> = Catalogue {
    id: "economic-role",
    name: "District economic roles",
    about: "What a district does for the city's living, and the housing, work, trade and \
            access it asks of its ground.",
    items: &[
        EconomicRoleFacts {
            entry: Entry::new(EconomicRole::Market, "Market exchange"),
            delta: DemandDelta {
                trade: 0.85,
                access: 0.60,
                civic: 0.25,
                ..DemandDelta::ZERO
            },
            draw: DistrictDraw {
                base: 0.7,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Arrivals, 2.),
                    DistrictTerm::new(DistrictMeasure::Dryness, 0.35),
                ],
                least: None,
            },
        },
        EconomicRoleFacts {
            entry: Entry::new(EconomicRole::Workshops, "Craft workshops"),
            delta: DemandDelta {
                work: 0.90,
                access: 0.35,
                ..DemandDelta::ZERO
            },
            draw: DistrictDraw {
                base: 0.6,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Industrial, 2.),
                    DistrictTerm::new(DistrictMeasure::Downwind, 0.85),
                    DistrictTerm::new(DistrictMeasure::ShallowSoil { below_m: 0.4 }, 0.35),
                ],
                least: None,
            },
        },
        EconomicRoleFacts {
            entry: Entry::new(EconomicRole::Freight, "Freight hub"),
            delta: DemandDelta {
                access: 0.65,
                trade: 0.50,
                work: 0.55,
                ..DemandDelta::ZERO
            },
            draw: DistrictDraw {
                base: 0.2,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Arrivals, 2.5),
                    DistrictTerm::new(DistrictMeasure::Port, 1.),
                ],
                least: None,
            },
        },
        EconomicRoleFacts {
            entry: Entry::new(EconomicRole::Provision, "Food provision"),
            delta: DemandDelta {
                work: 0.65,
                green: 0.25,
                access: 0.40,
                ..DemandDelta::ZERO
            },
            draw: DistrictDraw {
                base: 0.5,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Food, 1.8),
                    DistrictTerm::new(DistrictMeasure::Fertility, 1.15),
                ],
                least: None,
            },
        },
        EconomicRoleFacts {
            entry: Entry::new(EconomicRole::Households, "Household services"),
            delta: DemandDelta {
                housing: 0.45,
                trade: 0.45,
                access: 0.25,
                ..DemandDelta::ZERO
            },
            draw: DistrictDraw {
                base: 0.6,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Development, 1.),
                    DistrictTerm::new(DistrictMeasure::WindShelter, 0.3),
                ],
                least: None,
            },
        },
        EconomicRoleFacts {
            entry: Entry::new(EconomicRole::Learned, "Learned services"),
            delta: DemandDelta {
                civic: 0.80,
                green: 0.35,
                housing: 0.20,
                ..DemandDelta::ZERO
            },
            draw: DistrictDraw {
                base: 0.3,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Wealth, 1.5),
                    DistrictTerm::new(DistrictMeasure::Upwind, 0.45),
                    DistrictTerm::new(DistrictMeasure::WindShelter, 0.35),
                    DistrictTerm::new(DistrictMeasure::Hazard, -0.3),
                ],
                least: None,
            },
        },
    ],
};

/// How a people's street grain departs from the neutral.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SocialGrain {
    /// Added to the local urban intensity.
    pub density: f64,
    /// Multiplier on the spacing between streets.
    pub span: f64,
    /// Multiplier on the depth at which a block gains an interior alley.
    pub alley: f64,
    /// Added to the share of branches that end blind.
    pub dead_end: f64,
}

/// How a people divide their ground into lots.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SocialParcels {
    /// Multipliers on lot frontage and depth.
    pub frontage: f64,
    pub depth: f64,
    /// Household standing before the area's wealth.
    pub standing: f64,
    /// Green gap share left between lots.
    pub gap: f64,
    /// Propensity to carve a shared interior court.
    pub court: f64,
    /// Multiplier on lot width diversity, where the people set it over the street style.
    pub diversity: Option<f64>,
}

/// One [`SocialCharacter`] of [`SOCIAL_CHARACTERS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SocialCharacterFacts {
    #[serde(flatten)]
    pub entry: Entry<SocialCharacter>,
    pub delta: DemandDelta,
    pub grain: SocialGrain,
    pub parcels: SocialParcels,
    /// What draws a district to the character, before its civic order's multiplier.
    pub draw: DistrictDraw,
}
/// Social character follows the civic order's social weights and the local ground:
/// estates seek upwind, sheltered dry ground; tenements and newcomers take the margins.
impl Weighed<DistrictGround> for SocialCharacterFacts {
    fn weight(&self, d: &DistrictGround) -> f64 {
        let order = d.civic_order.item().social_weight(self.entry.key);
        let earlier = d
            .earlier_characters
            .iter()
            .filter(|c| **c == self.entry.key);
        (self.draw.on(d) * order).max(SOCIAL_CHARACTER_LEAST) / d.repeated(earlier.count())
    }
}
impl CatalogueItem for SocialCharacterFacts {
    type Key = SocialCharacter;
    fn entry(&self) -> &Entry<SocialCharacter> {
        &self.entry
    }
}
impl CatalogueKey for SocialCharacter {
    type Item = SocialCharacterFacts;
    fn catalogue() -> &'static Catalogue<SocialCharacterFacts> {
        &SOCIAL_CHARACTERS
    }
}
impl Closed for SocialCharacter {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

pub static SOCIAL_CHARACTERS: Catalogue<SocialCharacterFacts> = Catalogue {
    id: "social-character",
    name: "District social characters",
    about: "Who lives in a district and how they hold its ground, from crowded tenements to \
            patrician estates.",
    items: &[
        SocialCharacterFacts {
            entry: Entry::new(Tenements, "Crowded tenements"),
            delta: DemandDelta {
                housing: 0.65,
                density: 0.30,
                permeability: -0.20,
                ..DemandDelta::ZERO
            },
            grain: SocialGrain {
                density: 0.12,
                span: 0.84,
                alley: 0.86,
                dead_end: 0.0,
            },
            parcels: SocialParcels {
                frontage: 0.70,
                depth: 0.85,
                standing: 0.22,
                gap: 0.05,
                court: 0.65,
                diversity: None,
            },
            draw: DistrictDraw {
                base: 0.35,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Density, 1.),
                    DistrictTerm::new(DistrictMeasure::Poverty, 1.),
                    DistrictTerm::new(DistrictMeasure::Wetness, 0.75),
                    DistrictTerm::new(DistrictMeasure::Hazard, 0.65),
                ],
                least: None,
            },
        },
        SocialCharacterFacts {
            entry: Entry::new(Estates, "Patrician estates"),
            delta: DemandDelta {
                green: 0.55,
                density: -0.30,
                permeability: -0.32,
                ..DemandDelta::ZERO
            },
            grain: SocialGrain {
                density: -0.18,
                span: 1.28,
                alley: 1.28,
                dead_end: 0.08,
            },
            parcels: SocialParcels {
                frontage: 1.75,
                depth: 1.48,
                standing: 0.84,
                gap: 0.48,
                court: 0.20,
                diversity: None,
            },
            draw: DistrictDraw {
                base: 0.25,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Wealth, 1.4),
                    DistrictTerm::new(DistrictMeasure::Upwind, 0.75),
                    DistrictTerm::new(DistrictMeasure::WindShelter, 0.45),
                    DistrictTerm::new(DistrictMeasure::Wetness, -1.1),
                    DistrictTerm::new(DistrictMeasure::Hazard, -1.2),
                ],
                least: Some(0.05),
            },
        },
        SocialCharacterFacts {
            entry: Entry::new(Guild, "Guild commons"),
            delta: DemandDelta {
                civic: 0.48,
                work: 0.35,
                permeability: 0.13,
                ..DemandDelta::ZERO
            },
            grain: SocialGrain {
                density: 0.0,
                span: 0.95,
                alley: 1.0,
                dead_end: 0.0,
            },
            parcels: SocialParcels {
                frontage: 1.05,
                depth: 1.05,
                standing: 0.58,
                gap: 0.12,
                court: 0.38,
                diversity: None,
            },
            draw: DistrictDraw {
                base: 0.40,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Industrial, 1.),
                    DistrictTerm::new(DistrictMeasure::Wealth, 1.),
                ],
                least: None,
            },
        },
        SocialCharacterFacts {
            entry: Entry::new(Newcomers, "Newcomer quarter"),
            delta: DemandDelta {
                housing: 0.45,
                trade: 0.25,
                civic: 0.15,
                ..DemandDelta::ZERO
            },
            grain: SocialGrain {
                density: 0.04,
                span: 1.0,
                alley: 1.0,
                dead_end: 0.14,
            },
            parcels: SocialParcels {
                frontage: 0.88,
                depth: 0.92,
                standing: 0.34,
                gap: 0.16,
                court: 0.42,
                diversity: Some(1.25),
            },
            draw: DistrictDraw {
                base: 0.20,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Contact, 3.5),
                    DistrictTerm::new(DistrictMeasure::Arrivals, 1.),
                    DistrictTerm::new(DistrictMeasure::Wetness, 0.55),
                    DistrictTerm::new(DistrictMeasure::Hazard, 0.45),
                ],
                least: None,
            },
        },
        SocialCharacterFacts {
            entry: Entry::new(FreeCommons, "Free commons"),
            delta: DemandDelta {
                green: 0.40,
                civic: 0.40,
                permeability: 0.30,
                ..DemandDelta::ZERO
            },
            grain: SocialGrain {
                density: -0.06,
                span: 1.12,
                alley: 1.0,
                dead_end: 0.0,
            },
            parcels: SocialParcels {
                frontage: 1.16,
                depth: 1.10,
                standing: 0.52,
                gap: 0.28,
                court: 0.32,
                diversity: None,
            },
            draw: DistrictDraw {
                base: 0.35,
                terms: &[
                    DistrictTerm::new(DistrictMeasure::Food, 1.),
                    DistrictTerm::new(DistrictMeasure::WealthSpread, 1.),
                    DistrictTerm::new(DistrictMeasure::Woodland, 0.45),
                    DistrictTerm::new(DistrictMeasure::Fertility, 0.4),
                ],
                least: None,
            },
        },
    ],
};

/// One [`DistrictTrait`] of [`DISTRICT_TRAITS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DistrictTraitFacts {
    #[serde(flatten)]
    pub entry: Entry<DistrictTrait>,
    pub delta: DemandDelta,
}
impl DistrictTraitFacts {
    /// The craft whose landscape this trait expresses, if it is one.
    pub fn craft(&self) -> Option<Craft> {
        Craft::ALL
            .into_iter()
            .find(|c| DistrictTrait::of_craft(*c) == self.entry.key)
    }
}
impl DistrictTrait {
    /// The trait a district takes from a craft's landscape.
    pub fn of_craft(craft: Craft) -> Self {
        match craft {
            Craft::Fire => Self::FireHearth,
            Craft::Aurora => Self::AuroraSpire,
            Craft::Pressure => Self::PressureVault,
            Craft::Salt => Self::Ossuary,
            Craft::Greenwood => Self::Greenwood,
            Craft::Veil => Self::Veil,
            Craft::Hallowed => Self::HallowedGround,
        }
    }
}
impl CatalogueItem for DistrictTraitFacts {
    type Key = DistrictTrait;
    fn entry(&self) -> &Entry<DistrictTrait> {
        &self.entry
    }
}
impl CatalogueKey for DistrictTrait {
    type Item = DistrictTraitFacts;
    fn catalogue() -> &'static Catalogue<DistrictTraitFacts> {
        &DISTRICT_TRAITS
    }
}
impl Closed for DistrictTrait {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

const fn district_trait(entry: Entry<DistrictTrait>, delta: DemandDelta) -> DistrictTraitFacts {
    DistrictTraitFacts { entry, delta }
}

pub static DISTRICT_TRAITS: Catalogue<DistrictTraitFacts> = Catalogue {
    id: "district-trait",
    name: "District traits",
    about: "What sets a district apart from its role and people: a craft's landscape, water, \
            ruins, an outgrown wall, a notable resident or a creature's rookery.",
    items: &[
        district_trait(
            Entry::new(DistrictTrait::Ordinary, "Ordinary"),
            DemandDelta::ZERO,
        ),
        district_trait(
            Entry::new(DistrictTrait::Veil, "Veil discontinuity"),
            DemandDelta {
                permeability: -0.18,
                civic: 0.14,
                trade: 0.15,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::Greenwood, "Greenwood encroachment"),
            DemandDelta {
                green: 0.28,
                permeability: -0.12,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::Ossuary, "Salt ossuary"),
            DemandDelta {
                green: 0.12,
                civic: 0.24,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::FireHearth, "Fire hearthworks"),
            DemandDelta {
                work: 0.32,
                density: 0.10,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::AuroraSpire, "Aurora sanctum"),
            DemandDelta {
                civic: 0.28,
                green: 0.10,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::PressureVault, "Pressure wharf"),
            DemandDelta {
                work: 0.20,
                access: 0.24,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::HallowedGround, "Hallowed precinct"),
            DemandDelta {
                civic: 0.26,
                green: 0.18,
                permeability: 0.10,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::Flood, "Flood exposure"),
            DemandDelta {
                green: 0.24,
                permeability: -0.12,
                density: -0.10,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::Spring, "Reliable spring"),
            DemandDelta {
                green: 0.16,
                civic: 0.20,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::Ruins, "Ancient ruins"),
            DemandDelta {
                permeability: -0.18,
                civic: 0.14,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::OldWall, "Outgrown wall"),
            DemandDelta {
                permeability: -0.15,
                green: 0.15,
                density: 0.08,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::Resident, "Notable resident"),
            DemandDelta {
                trade: 0.20,
                access: 0.12,
                civic: 0.12,
                ..DemandDelta::ZERO
            },
        ),
        district_trait(
            Entry::new(DistrictTrait::Rookery, "Creature rookery"),
            DemandDelta {
                green: 0.22,
                permeability: -0.12,
                ..DemandDelta::ZERO
            },
        ),
    ],
};

/// City-founded major works (wonder-scale monuments distinct from regional places).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum UrbanWorkKind {
    GrandPalace,
    Citadel,
    GreatLibrary,
    Cathedral,
    GrandHarbor,
    Colossus,
    ArcaneSanctum,
}
impl UrbanWorkKind {
    pub const ALL: [Self; 7] = [
        Self::GrandPalace,
        Self::Citadel,
        Self::GreatLibrary,
        Self::Cathedral,
        Self::GrandHarbor,
        Self::Colossus,
        Self::ArcaneSanctum,
    ];
}

/// One work of [`URBAN_WORKS`]; its id is the label its destinations carry.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UrbanWorkFacts {
    #[serde(flatten)]
    pub entry: Entry<UrbanWorkKind>,
    /// Ground the work claims (m²), from a barely developed city to a fully developed one.
    pub area_m2: Span,
    pub influence_m: f64,
    pub site_preference: UrbanSitePreference,
    pub footprint: CompoundFootprint,
    /// The civic orders that raise the work.
    pub orders: &'static [CivicOrder],
    /// Regional places a city already holds that stand for the work, so it is not built again.
    pub inherited_as: &'static [PlaceKind],
    pub requires_water: bool,
    pub requires_craft: bool,
}
/// What a city brings to the choice of its next major work.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkGround {
    /// The city's civic order; a work the order raises draws more.
    pub civic_order: CivicOrder,
    /// Whether the city holds water, inland or on a coast; a work that needs water is
    /// raised only where it does.
    pub has_water: bool,
    /// Whether the city practises a craft; a work of a craft is raised only where it does.
    pub practises_craft: bool,
    /// Regional places the city inherits; a work one of them stands for is not raised.
    pub inherited: Vec<PlaceKind>,
}
impl WorkGround {
    /// The ground of a city under `charter` that holds water or not and inherits these
    /// regional places.
    pub fn new(charter: &CityCharter, has_water: bool, inherited: &[PlaceKind]) -> Self {
        Self {
            civic_order: charter.civic_order,
            has_water,
            practises_craft: charter.practised_craft.is_some(),
            inherited: inherited.to_vec(),
        }
    }
}
impl Inputs for WorkGround {
    fn typical() -> Self {
        Self {
            civic_order: CivicOrder::CouncilOfElders,
            has_water: true,
            practises_craft: false,
            inherited: Vec::new(),
        }
    }
}
/// Weight of any work a city can raise.
const WORK_BASE_WEIGHT: f64 = 1.0;
/// Added weight of a work the city's civic order raises.
const WORK_ORDER_WEIGHT: f64 = 2.2;
/// Added weight of a work of the craft a city practises.
const WORK_CRAFT_WEIGHT: f64 = 1.5;

impl Weighed<WorkGround> for UrbanWorkFacts {
    fn weight(&self, g: &WorkGround) -> f64 {
        let barred = (self.requires_water && !g.has_water)
            || (self.requires_craft && !g.practises_craft)
            || self.inherited_as.iter().any(|k| g.inherited.contains(k));
        if barred {
            return 0.;
        }
        let order = if self.orders.contains(&g.civic_order) {
            WORK_ORDER_WEIGHT
        } else {
            0.
        };
        let craft = if self.requires_craft {
            WORK_CRAFT_WEIGHT
        } else {
            0.
        };
        WORK_BASE_WEIGHT + order + craft
    }
}
impl CatalogueItem for UrbanWorkFacts {
    type Key = UrbanWorkKind;
    fn entry(&self) -> &Entry<UrbanWorkKind> {
        &self.entry
    }
}
impl CatalogueKey for UrbanWorkKind {
    type Item = UrbanWorkFacts;
    fn catalogue() -> &'static Catalogue<UrbanWorkFacts> {
        &URBAN_WORKS
    }
}
impl Closed for UrbanWorkKind {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

pub static URBAN_WORKS: Catalogue<UrbanWorkFacts> = Catalogue {
    id: "urban-work",
    name: "Urban major works",
    about: "Wonder-scale monuments a city founds for itself, apart from the regional places \
            it inherits.",
    items: &[
        UrbanWorkFacts {
            entry: Entry::new(UrbanWorkKind::GrandPalace, "Grand palace"),
            area_m2: Span::new(10_000., 30_000.),
            influence_m: 480.,
            site_preference: UrbanSitePreference::HighGround,
            footprint: CompoundFootprint::Courtyard,
            orders: &[
                CivicOrder::PrincelySeat,
                CivicOrder::Autocracy,
                CivicOrder::SlaveHolding,
            ],
            inherited_as: &[PlaceKind::Palace],
            requires_water: false,
            requires_craft: false,
        },
        UrbanWorkFacts {
            entry: Entry::new(UrbanWorkKind::Citadel, "Citadel"),
            area_m2: Span::new(8_000., 24_000.),
            influence_m: 440.,
            site_preference: UrbanSitePreference::HighGround,
            footprint: CompoundFootprint::Bastion,
            orders: &[
                CivicOrder::Autocracy,
                CivicOrder::PrincelySeat,
                CivicOrder::CouncilOfElders,
            ],
            inherited_as: &[PlaceKind::Fortress],
            requires_water: false,
            requires_craft: false,
        },
        UrbanWorkFacts {
            entry: Entry::new(UrbanWorkKind::GreatLibrary, "Great library"),
            area_m2: Span::new(5_000., 16_000.),
            influence_m: 380.,
            site_preference: UrbanSitePreference::Central,
            footprint: CompoundFootprint::Courtyard,
            orders: &[
                CivicOrder::Democracy,
                CivicOrder::MerchantCouncil,
                CivicOrder::CouncilOfElders,
            ],
            inherited_as: &[PlaceKind::Academy],
            requires_water: false,
            requires_craft: false,
        },
        UrbanWorkFacts {
            entry: Entry::new(UrbanWorkKind::Cathedral, "Cathedral"),
            area_m2: Span::new(6_000., 20_000.),
            influence_m: 420.,
            site_preference: UrbanSitePreference::HighGround,
            footprint: CompoundFootprint::Courtyard,
            orders: &[CivicOrder::Theocracy, CivicOrder::PrincelySeat],
            inherited_as: &[PlaceKind::Temple, PlaceKind::Sanctuary],
            requires_water: false,
            requires_craft: false,
        },
        UrbanWorkFacts {
            entry: Entry::new(UrbanWorkKind::GrandHarbor, "Grand harbor"),
            area_m2: Span::new(9_000., 28_000.),
            influence_m: 450.,
            site_preference: UrbanSitePreference::Waterfront,
            footprint: CompoundFootprint::Quay,
            orders: &[
                CivicOrder::MerchantCouncil,
                CivicOrder::Freehold,
                CivicOrder::Democracy,
            ],
            inherited_as: &[PlaceKind::Harbor],
            requires_water: true,
            requires_craft: false,
        },
        UrbanWorkFacts {
            entry: Entry::new(UrbanWorkKind::Colossus, "Colossus"),
            area_m2: Span::new(4_500., 12_000.),
            influence_m: 400.,
            site_preference: UrbanSitePreference::HighGround,
            footprint: CompoundFootprint::Precinct,
            orders: &[
                CivicOrder::Autocracy,
                CivicOrder::Theocracy,
                CivicOrder::PrincelySeat,
            ],
            inherited_as: &[],
            requires_water: false,
            requires_craft: false,
        },
        UrbanWorkFacts {
            entry: Entry::new(UrbanWorkKind::ArcaneSanctum, "Arcane sanctum"),
            area_m2: Span::new(5_500., 18_000.),
            influence_m: 420.,
            site_preference: UrbanSitePreference::Central,
            footprint: CompoundFootprint::Precinct,
            orders: &[
                CivicOrder::Theocracy,
                CivicOrder::CouncilOfElders,
                CivicOrder::MerchantCouncil,
            ],
            inherited_as: &[],
            requires_water: false,
            requires_craft: true,
        },
    ],
};

/// The compound silhouette of an urban major-work destination.
pub fn compound_footprint_for_destination(
    d: &super::Destination,
    places: &crate::civilization::RegionalPlaces,
) -> CompoundFootprint {
    if let Some(place) = d
        .source
        .and_then(|src| places.sites.iter().find(|p| p.id == src))
    {
        return place.kind.item().footprint;
    }
    if let Some(work) = URBAN_WORKS.iter().find(|w| w.id() == d.label) {
        return work.footprint;
    }
    CompoundFootprint::Courtyard
}

/// Prominent everyday/specialized city-map POI anchors (strictly distinct from Major Works).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum HotspotKind {
    MarketHall,
    GuildHall,
    GrandInn,
    Shrine,
    Foundry,
    Wharf,
    Scriptorium,
    CraftSanctum,
    Watchhouse,
    Exchange,
}
impl HotspotKind {
    pub const ALL: [Self; 10] = [
        Self::MarketHall,
        Self::GuildHall,
        Self::GrandInn,
        Self::Shrine,
        Self::Foundry,
        Self::Wharf,
        Self::Scriptorium,
        Self::CraftSanctum,
        Self::Watchhouse,
        Self::Exchange,
    ];
}

/// One hotspot of [`HOTSPOTS`]; its id is the label its destinations carry.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HotspotFacts {
    #[serde(flatten)]
    pub entry: Entry<HotspotKind>,
    /// Ground the hotspot claims (m²), from a barely developed city to a fully developed one.
    pub area_m2: Span,
    pub influence_m: f64,
    pub site_preference: UrbanSitePreference,
    /// The district roles the hotspot serves.
    pub roles: &'static [EconomicRole],
    pub requires_craft: bool,
}
/// What a district brings to the choice of its hotspots.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HotspotGround {
    /// The district's economic role; a hotspot serving it draws more.
    pub role: EconomicRole,
    /// Whether the city holds water, inland or on a coast; a waterfront hotspot is held
    /// only where it does.
    pub has_water: bool,
    /// Whether the city practises a craft; a hotspot of a craft is held only where it
    /// does.
    pub practises_craft: bool,
}
impl HotspotGround {
    /// The ground of `district`, in a city under `charter` that holds water or not.
    pub fn new(district: &DistrictProgram, charter: &CityCharter, has_water: bool) -> Self {
        Self {
            role: district.role,
            has_water,
            practises_craft: charter.practised_craft.is_some(),
        }
    }
}
impl Inputs for HotspotGround {
    fn typical() -> Self {
        Self {
            role: EconomicRole::Market,
            has_water: true,
            practises_craft: false,
        }
    }
}
/// Weight of any hotspot a district can hold.
const HOTSPOT_BASE_WEIGHT: f64 = 0.25;
/// Added weight of a hotspot serving the district's role.
const HOTSPOT_ROLE_WEIGHT: f64 = 2.4;
/// Added weight of a hotspot of the craft a city practises.
const HOTSPOT_CRAFT_WEIGHT: f64 = 1.6;

impl Weighed<HotspotGround> for HotspotFacts {
    fn weight(&self, g: &HotspotGround) -> f64 {
        let barred = (self.requires_craft && !g.practises_craft)
            || (self.site_preference == UrbanSitePreference::Waterfront && !g.has_water);
        if barred {
            return 0.;
        }
        let role = if self.roles.contains(&g.role) {
            HOTSPOT_ROLE_WEIGHT
        } else {
            0.
        };
        let craft = if self.requires_craft {
            HOTSPOT_CRAFT_WEIGHT
        } else {
            0.
        };
        HOTSPOT_BASE_WEIGHT + role + craft
    }
}
impl CatalogueItem for HotspotFacts {
    type Key = HotspotKind;
    fn entry(&self) -> &Entry<HotspotKind> {
        &self.entry
    }
}
impl CatalogueKey for HotspotKind {
    type Item = HotspotFacts;
    fn catalogue() -> &'static Catalogue<HotspotFacts> {
        &HOTSPOTS
    }
}
impl Closed for HotspotKind {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

pub static HOTSPOTS: Catalogue<HotspotFacts> = Catalogue {
    id: "hotspot",
    name: "District hotspots",
    about: "Everyday and specialised places a city district gathers around, each a focal \
            anchor that carves no large void.",
    items: &[
        HotspotFacts {
            entry: Entry::new(HotspotKind::MarketHall, "Market hall"),
            area_m2: Span::new(1_200., 3_200.),
            influence_m: 220.,
            site_preference: UrbanSitePreference::Central,
            roles: &[EconomicRole::Market, EconomicRole::Provision],
            requires_craft: false,
        },
        HotspotFacts {
            entry: Entry::new(HotspotKind::GuildHall, "Guild hall"),
            area_m2: Span::new(900., 2_400.),
            influence_m: 190.,
            site_preference: UrbanSitePreference::Central,
            roles: &[EconomicRole::Workshops, EconomicRole::Market],
            requires_craft: false,
        },
        HotspotFacts {
            entry: Entry::new(HotspotKind::GrandInn, "Grand inn"),
            area_m2: Span::new(700., 1_800.),
            influence_m: 170.,
            site_preference: UrbanSitePreference::Edge,
            roles: &[
                EconomicRole::Households,
                EconomicRole::Freight,
                EconomicRole::Market,
            ],
            requires_craft: false,
        },
        HotspotFacts {
            entry: Entry::new(HotspotKind::Shrine, "Shrine"),
            area_m2: Span::new(600., 1_600.),
            influence_m: 180.,
            site_preference: UrbanSitePreference::HighGround,
            roles: &[EconomicRole::Learned, EconomicRole::Households],
            requires_craft: false,
        },
        HotspotFacts {
            entry: Entry::new(HotspotKind::Foundry, "Foundry"),
            area_m2: Span::new(1_100., 2_800.),
            influence_m: 200.,
            site_preference: UrbanSitePreference::Edge,
            roles: &[EconomicRole::Workshops, EconomicRole::Freight],
            requires_craft: false,
        },
        HotspotFacts {
            entry: Entry::new(HotspotKind::Wharf, "Wharf"),
            area_m2: Span::new(1_000., 2_600.),
            influence_m: 210.,
            site_preference: UrbanSitePreference::Waterfront,
            roles: &[EconomicRole::Freight, EconomicRole::Provision],
            requires_craft: false,
        },
        HotspotFacts {
            entry: Entry::new(HotspotKind::Scriptorium, "Scriptorium"),
            area_m2: Span::new(800., 2_200.),
            influence_m: 200.,
            site_preference: UrbanSitePreference::HighGround,
            roles: &[EconomicRole::Learned],
            requires_craft: false,
        },
        HotspotFacts {
            entry: Entry::new(HotspotKind::CraftSanctum, "Craft sanctum"),
            area_m2: Span::new(900., 2_500.),
            influence_m: 240.,
            site_preference: UrbanSitePreference::Central,
            roles: &[EconomicRole::Learned, EconomicRole::Workshops],
            requires_craft: true,
        },
        HotspotFacts {
            entry: Entry::new(HotspotKind::Watchhouse, "Watchhouse"),
            area_m2: Span::new(600., 1_400.),
            influence_m: 160.,
            site_preference: UrbanSitePreference::Edge,
            roles: &[EconomicRole::Households, EconomicRole::Freight],
            requires_craft: false,
        },
        HotspotFacts {
            entry: Entry::new(HotspotKind::Exchange, "Exchange"),
            area_m2: Span::new(1_000., 2_800.),
            influence_m: 230.,
            site_preference: UrbanSitePreference::Central,
            roles: &[EconomicRole::Market, EconomicRole::Freight],
            requires_craft: false,
        },
    ],
};

/// Expected city-scale major works by population band (Forgotten Realms scale).
pub fn expected_major_works(population: u64) -> f64 {
    match population {
        1_000_000.. => 4.5,
        300_000.. => 2.6,
        100_000.. => 1.8,
        50_000.. => 1.0,
        _ => 0.5,
    }
}

/// Physical ward catchment reach (m) scaled monotonically by city body radius.
pub fn ward_reach_m(body_area_m2: f64, catchment_scale: f64) -> f64 {
    let radius = (body_area_m2.max(1.) / std::f64::consts::PI).sqrt();
    let natural = (BASE_WARD_REACH_M * (radius / REF_CITY_RADIUS_M).powf(WARD_REACH_EXP))
        .clamp(MIN_WARD_REACH_M, MAX_WARD_REACH_M);
    (natural / catchment_scale.max(0.1)).clamp(MIN_WARD_REACH_M * 0.5, MAX_WARD_REACH_M * 3.)
}
