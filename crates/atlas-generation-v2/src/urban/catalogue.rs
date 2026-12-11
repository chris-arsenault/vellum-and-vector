//! Declarative catalogue of urban-native kinds: civic orders, economic roles, social
//! characters, district traits, city-founded major works, and district hotspot POIs.
//!
//! Keeps facts separated from `urban/program.rs` and `urban/character.rs`. Regional
//! [`crate::civilization::PlaceKind`] facts stay in
//! [`crate::civilization::catalogues::places::PLACE_SPECS`] (single source of truth).
use super::{DistrictTrait, EconomicRole, SocialCharacter};
use crate::{
    civilization::{catalogues::places::UrbanSitePreference, Governance, SettlementRole},
    crafts::Craft,
};
use serde::{Deserialize, Serialize};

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

/// Architectural compound silhouette family for a city-scale Major Work (never a plain circle).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CompoundFootprint {
    /// Chamfered rectangular or winged courtyard compound (palaces, cathedrals, academies).
    Courtyard,
    /// Salient angular fortified bastion/keep (citadels, fortresses).
    Bastion,
    /// Elongated waterfront basin/quay apron aligned to shore (harbors).
    Quay,
    /// Organic walled sanctuary precinct (arcane sanctums, great works, colossus).
    Precinct,
}

/// Orthogonal city-wide governance and spatial posture (never an economic role).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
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

/// Spatial posture derived from [`CivicOrder`], consumed downstream without enum dispatch.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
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
#[derive(Clone, Copy, Debug, Default)]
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

/// Declarative specification for one [`CivicOrder`].
#[derive(Clone, Copy, Debug)]
pub struct CivicOrderSpec {
    pub kind: CivicOrder,
    pub label: &'static str,
    pub posture: OrderPosture,
    /// Upstream `Cultures` governance kinds that strongly favour this civic order.
    pub governance_affinity: &'static [Governance],
    /// Settlement roles that add affinity for this civic order.
    pub role_affinity: &'static [SettlementRole],
    /// Prosperity weight (`+` favours wealthy cities, `-` favours leaner sites).
    pub prosperity_bias: f64,
    /// Orthogonal multipliers on [`SocialCharacter`] draws (`[Tenements, Estates, Guild, Newcomers, FreeCommons]`).
    pub social_weights: [f64; 5],
}

pub const CIVIC_ORDERS: &[CivicOrderSpec] = &[
    CivicOrderSpec {
        kind: CivicOrder::PrincelySeat,
        label: "princely-seat",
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
        social_weights: [1.0, 1.9, 1.0, 0.9, 0.5],
    },
    CivicOrderSpec {
        kind: CivicOrder::CouncilOfElders,
        label: "council-of-elders",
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
        social_weights: [0.9, 1.1, 1.3, 0.7, 1.2],
    },
    CivicOrderSpec {
        kind: CivicOrder::Autocracy,
        label: "autocracy",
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
        social_weights: [1.5, 1.7, 0.8, 1.0, 0.35],
    },
    CivicOrderSpec {
        kind: CivicOrder::SlaveHolding,
        label: "slave-holding",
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
        social_weights: [2.0, 2.1, 0.7, 1.3, 0.2],
    },
    CivicOrderSpec {
        kind: CivicOrder::Freehold,
        label: "freehold",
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
        social_weights: [0.8, 0.6, 1.4, 1.2, 1.8],
    },
    CivicOrderSpec {
        kind: CivicOrder::Democracy,
        label: "democracy",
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
        social_weights: [0.9, 0.7, 1.5, 1.3, 1.9],
    },
    CivicOrderSpec {
        kind: CivicOrder::MerchantCouncil,
        label: "merchant-council",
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
        social_weights: [1.0, 1.4, 1.8, 1.5, 0.8],
    },
    CivicOrderSpec {
        kind: CivicOrder::Theocracy,
        label: "theocracy",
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
        social_weights: [1.1, 1.3, 1.3, 0.8, 0.7],
    },
];

pub fn civic_order_spec(kind: CivicOrder) -> &'static CivicOrderSpec {
    CIVIC_ORDERS
        .iter()
        .find(|s| s.kind == kind)
        .expect("every CivicOrder has a CivicOrderSpec entry")
}

/// Declarative specification for one [`EconomicRole`].
#[derive(Clone, Copy, Debug)]
pub struct EconomicRoleSpec {
    pub kind: EconomicRole,
    pub label: &'static str,
    pub delta: DemandDelta,
}

pub const ECONOMIC_ROLES: &[EconomicRoleSpec] = &[
    EconomicRoleSpec {
        kind: EconomicRole::Market,
        label: "market-exchange",
        delta: DemandDelta {
            trade: 0.85,
            access: 0.60,
            civic: 0.25,
            ..DemandDelta::ZERO
        },
    },
    EconomicRoleSpec {
        kind: EconomicRole::Workshops,
        label: "craft-workshops",
        delta: DemandDelta {
            work: 0.90,
            access: 0.35,
            ..DemandDelta::ZERO
        },
    },
    EconomicRoleSpec {
        kind: EconomicRole::Freight,
        label: "freight-hub",
        delta: DemandDelta {
            access: 0.65,
            trade: 0.50,
            work: 0.55,
            ..DemandDelta::ZERO
        },
    },
    EconomicRoleSpec {
        kind: EconomicRole::Provision,
        label: "food-provision",
        delta: DemandDelta {
            work: 0.65,
            green: 0.25,
            access: 0.40,
            ..DemandDelta::ZERO
        },
    },
    EconomicRoleSpec {
        kind: EconomicRole::Households,
        label: "household-services",
        delta: DemandDelta {
            housing: 0.45,
            trade: 0.45,
            access: 0.25,
            ..DemandDelta::ZERO
        },
    },
    EconomicRoleSpec {
        kind: EconomicRole::Learned,
        label: "learned-services",
        delta: DemandDelta {
            civic: 0.80,
            green: 0.35,
            housing: 0.20,
            ..DemandDelta::ZERO
        },
    },
];

pub fn economic_role_spec(kind: EconomicRole) -> &'static EconomicRoleSpec {
    ECONOMIC_ROLES
        .iter()
        .find(|s| s.kind == kind)
        .expect("every EconomicRole has an EconomicRoleSpec entry")
}

/// Declarative specification for one [`SocialCharacter`].
#[derive(Clone, Copy, Debug)]
pub struct SocialCharacterSpec {
    pub kind: SocialCharacter,
    pub index: usize,
    pub label: &'static str,
    pub delta: DemandDelta,
}

pub const SOCIAL_CHARACTERS: &[SocialCharacterSpec] = &[
    SocialCharacterSpec {
        kind: SocialCharacter::Tenements,
        index: 0,
        label: "crowded-tenements",
        delta: DemandDelta {
            housing: 0.65,
            density: 0.30,
            permeability: -0.20,
            ..DemandDelta::ZERO
        },
    },
    SocialCharacterSpec {
        kind: SocialCharacter::Estates,
        index: 1,
        label: "patrician-estates",
        delta: DemandDelta {
            green: 0.55,
            density: -0.30,
            permeability: -0.32,
            ..DemandDelta::ZERO
        },
    },
    SocialCharacterSpec {
        kind: SocialCharacter::Guild,
        index: 2,
        label: "guild-commons",
        delta: DemandDelta {
            civic: 0.48,
            work: 0.35,
            permeability: 0.13,
            ..DemandDelta::ZERO
        },
    },
    SocialCharacterSpec {
        kind: SocialCharacter::Newcomers,
        index: 3,
        label: "newcomer-quarter",
        delta: DemandDelta {
            housing: 0.45,
            trade: 0.25,
            civic: 0.15,
            ..DemandDelta::ZERO
        },
    },
    SocialCharacterSpec {
        kind: SocialCharacter::FreeCommons,
        index: 4,
        label: "free-commons",
        delta: DemandDelta {
            green: 0.40,
            civic: 0.40,
            permeability: 0.30,
            ..DemandDelta::ZERO
        },
    },
];

pub fn social_character_spec(kind: SocialCharacter) -> &'static SocialCharacterSpec {
    SOCIAL_CHARACTERS
        .iter()
        .find(|s| s.kind == kind)
        .expect("every SocialCharacter has a SocialCharacterSpec entry")
}

/// Declarative specification for one [`DistrictTrait`].
#[derive(Clone, Copy, Debug)]
pub struct DistrictTraitSpec {
    pub kind: DistrictTrait,
    pub label: &'static str,
    /// Associated magic craft when this trait is a magical landscape expression.
    pub craft: Option<Craft>,
    pub delta: DemandDelta,
}

pub const DISTRICT_TRAITS: &[DistrictTraitSpec] = &[
    DistrictTraitSpec {
        kind: DistrictTrait::Ordinary,
        label: "ordinary",
        craft: None,
        delta: DemandDelta::ZERO,
    },
    DistrictTraitSpec {
        kind: DistrictTrait::Veil,
        label: "veil-discontinuity",
        craft: Some(Craft::Veil),
        delta: DemandDelta {
            permeability: -0.18,
            civic: 0.14,
            trade: 0.15,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::Greenwood,
        label: "greenwood-encroachment",
        craft: Some(Craft::Greenwood),
        delta: DemandDelta {
            green: 0.28,
            permeability: -0.12,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::Ossuary,
        label: "salt-ossuary",
        craft: Some(Craft::Salt),
        delta: DemandDelta {
            green: 0.12,
            civic: 0.24,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::FireHearth,
        label: "fire-hearthworks",
        craft: Some(Craft::Fire),
        delta: DemandDelta {
            work: 0.32,
            density: 0.10,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::AuroraSpire,
        label: "aurora-sanctum",
        craft: Some(Craft::Aurora),
        delta: DemandDelta {
            civic: 0.28,
            green: 0.10,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::PressureVault,
        label: "pressure-wharf",
        craft: Some(Craft::Pressure),
        delta: DemandDelta {
            work: 0.20,
            access: 0.24,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::HallowedGround,
        label: "hallowed-precinct",
        craft: Some(Craft::Hallowed),
        delta: DemandDelta {
            civic: 0.26,
            green: 0.18,
            permeability: 0.10,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::Flood,
        label: "flood-exposure",
        craft: None,
        delta: DemandDelta {
            green: 0.24,
            permeability: -0.12,
            density: -0.10,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::Spring,
        label: "reliable-spring",
        craft: None,
        delta: DemandDelta {
            green: 0.16,
            civic: 0.20,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::Ruins,
        label: "ancient-ruins",
        craft: None,
        delta: DemandDelta {
            permeability: -0.18,
            civic: 0.14,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::OldWall,
        label: "outgrown-wall",
        craft: None,
        delta: DemandDelta {
            permeability: -0.15,
            green: 0.15,
            density: 0.08,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::Resident,
        label: "notable-resident",
        craft: None,
        delta: DemandDelta {
            trade: 0.20,
            access: 0.12,
            civic: 0.12,
            ..DemandDelta::ZERO
        },
    },
    DistrictTraitSpec {
        kind: DistrictTrait::Rookery,
        label: "creature-rookery",
        craft: None,
        delta: DemandDelta {
            green: 0.22,
            permeability: -0.12,
            ..DemandDelta::ZERO
        },
    },
];

pub fn district_trait_spec(kind: DistrictTrait) -> &'static DistrictTraitSpec {
    DISTRICT_TRAITS
        .iter()
        .find(|s| s.kind == kind)
        .expect("every DistrictTrait has a DistrictTraitSpec entry")
}

pub fn trait_for_craft(craft: Craft) -> DistrictTrait {
    DISTRICT_TRAITS
        .iter()
        .find(|s| s.craft == Some(craft))
        .expect("every Craft has a matching DistrictTrait")
        .kind
}

/// City-founded major works (wonder-scale monuments distinct from regional places).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UrbanWorkKind {
    GrandPalace,
    Citadel,
    GreatLibrary,
    Cathedral,
    GrandHarbor,
    Colossus,
    ArcaneSanctum,
}

#[derive(Clone, Copy, Debug)]
pub struct UrbanWorkSpec {
    pub kind: UrbanWorkKind,
    pub label: &'static str,
    pub area_m2: [f64; 2],
    pub influence_m: f64,
    pub site_preference: UrbanSitePreference,
    pub footprint: CompoundFootprint,
    pub orders: &'static [CivicOrder],
    pub requires_water: bool,
    pub requires_craft: bool,
}

pub const URBAN_WORKS: &[UrbanWorkSpec] = &[
    UrbanWorkSpec {
        kind: UrbanWorkKind::GrandPalace,
        label: "grand-palace",
        area_m2: [10_000., 30_000.],
        influence_m: 480.,
        site_preference: UrbanSitePreference::HighGround,
        footprint: CompoundFootprint::Courtyard,
        orders: &[
            CivicOrder::PrincelySeat,
            CivicOrder::Autocracy,
            CivicOrder::SlaveHolding,
        ],
        requires_water: false,
        requires_craft: false,
    },
    UrbanWorkSpec {
        kind: UrbanWorkKind::Citadel,
        label: "citadel",
        area_m2: [8_000., 24_000.],
        influence_m: 440.,
        site_preference: UrbanSitePreference::HighGround,
        footprint: CompoundFootprint::Bastion,
        orders: &[
            CivicOrder::Autocracy,
            CivicOrder::PrincelySeat,
            CivicOrder::CouncilOfElders,
        ],
        requires_water: false,
        requires_craft: false,
    },
    UrbanWorkSpec {
        kind: UrbanWorkKind::GreatLibrary,
        label: "great-library",
        area_m2: [5_000., 16_000.],
        influence_m: 380.,
        site_preference: UrbanSitePreference::Central,
        footprint: CompoundFootprint::Courtyard,
        orders: &[
            CivicOrder::Democracy,
            CivicOrder::MerchantCouncil,
            CivicOrder::CouncilOfElders,
        ],
        requires_water: false,
        requires_craft: false,
    },
    UrbanWorkSpec {
        kind: UrbanWorkKind::Cathedral,
        label: "cathedral",
        area_m2: [6_000., 20_000.],
        influence_m: 420.,
        site_preference: UrbanSitePreference::HighGround,
        footprint: CompoundFootprint::Courtyard,
        orders: &[CivicOrder::Theocracy, CivicOrder::PrincelySeat],
        requires_water: false,
        requires_craft: false,
    },
    UrbanWorkSpec {
        kind: UrbanWorkKind::GrandHarbor,
        label: "grand-harbor",
        area_m2: [9_000., 28_000.],
        influence_m: 450.,
        site_preference: UrbanSitePreference::Waterfront,
        footprint: CompoundFootprint::Quay,
        orders: &[
            CivicOrder::MerchantCouncil,
            CivicOrder::Freehold,
            CivicOrder::Democracy,
        ],
        requires_water: true,
        requires_craft: false,
    },
    UrbanWorkSpec {
        kind: UrbanWorkKind::Colossus,
        label: "colossus",
        area_m2: [4_500., 12_000.],
        influence_m: 400.,
        site_preference: UrbanSitePreference::HighGround,
        footprint: CompoundFootprint::Precinct,
        orders: &[
            CivicOrder::Autocracy,
            CivicOrder::Theocracy,
            CivicOrder::PrincelySeat,
        ],
        requires_water: false,
        requires_craft: false,
    },
    UrbanWorkSpec {
        kind: UrbanWorkKind::ArcaneSanctum,
        label: "arcane-sanctum",
        area_m2: [5_500., 18_000.],
        influence_m: 420.,
        site_preference: UrbanSitePreference::Central,
        footprint: CompoundFootprint::Precinct,
        orders: &[
            CivicOrder::Theocracy,
            CivicOrder::CouncilOfElders,
            CivicOrder::MerchantCouncil,
        ],
        requires_water: false,
        requires_craft: true,
    },
];

/// Declarative compound silhouette for a regional [`crate::civilization::PlaceKind`].
pub fn compound_footprint_for_place(kind: crate::civilization::PlaceKind) -> CompoundFootprint {
    use crate::civilization::PlaceKind;
    match kind {
        PlaceKind::Fortress => CompoundFootprint::Bastion,
        PlaceKind::Harbor | PlaceKind::FerryLanding | PlaceKind::SoundingStation => {
            CompoundFootprint::Quay
        }
        PlaceKind::Palace
        | PlaceKind::Academy
        | PlaceKind::Temple
        | PlaceKind::MarketHall
        | PlaceKind::ForgeHall
        | PlaceKind::IceArchive
        | PlaceKind::OathCourt => CompoundFootprint::Courtyard,
        _ => CompoundFootprint::Precinct,
    }
}

/// Look up the declarative [`CompoundFootprint`] for an urban major-work destination.
pub fn compound_footprint_for_destination(
    d: &super::Destination,
    places: &crate::civilization::RegionalPlaces,
) -> CompoundFootprint {
    if let Some(place) = d
        .source
        .and_then(|src| places.sites.iter().find(|p| p.id == src))
    {
        return compound_footprint_for_place(place.kind);
    }
    if let Some(spec) = URBAN_WORKS.iter().find(|w| w.label == d.label) {
        return spec.footprint;
    }
    CompoundFootprint::Courtyard
}

/// Prominent everyday/specialized city-map POI anchors (strictly distinct from Major Works).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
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

#[derive(Clone, Copy, Debug)]
pub struct HotspotSpec {
    pub kind: HotspotKind,
    pub label: &'static str,
    pub area_m2: [f64; 2],
    pub influence_m: f64,
    pub site_preference: UrbanSitePreference,
    pub roles: &'static [EconomicRole],
    pub requires_craft: bool,
}

pub const HOTSPOT_SPECS: &[HotspotSpec] = &[
    HotspotSpec {
        kind: HotspotKind::MarketHall,
        label: "market-hall",
        area_m2: [1_200., 3_200.],
        influence_m: 220.,
        site_preference: UrbanSitePreference::Central,
        roles: &[EconomicRole::Market, EconomicRole::Provision],
        requires_craft: false,
    },
    HotspotSpec {
        kind: HotspotKind::GuildHall,
        label: "guild-hall",
        area_m2: [900., 2_400.],
        influence_m: 190.,
        site_preference: UrbanSitePreference::Central,
        roles: &[EconomicRole::Workshops, EconomicRole::Market],
        requires_craft: false,
    },
    HotspotSpec {
        kind: HotspotKind::GrandInn,
        label: "grand-inn",
        area_m2: [700., 1_800.],
        influence_m: 170.,
        site_preference: UrbanSitePreference::Edge,
        roles: &[
            EconomicRole::Households,
            EconomicRole::Freight,
            EconomicRole::Market,
        ],
        requires_craft: false,
    },
    HotspotSpec {
        kind: HotspotKind::Shrine,
        label: "shrine",
        area_m2: [600., 1_600.],
        influence_m: 180.,
        site_preference: UrbanSitePreference::HighGround,
        roles: &[EconomicRole::Learned, EconomicRole::Households],
        requires_craft: false,
    },
    HotspotSpec {
        kind: HotspotKind::Foundry,
        label: "foundry",
        area_m2: [1_100., 2_800.],
        influence_m: 200.,
        site_preference: UrbanSitePreference::Edge,
        roles: &[EconomicRole::Workshops, EconomicRole::Freight],
        requires_craft: false,
    },
    HotspotSpec {
        kind: HotspotKind::Wharf,
        label: "wharf",
        area_m2: [1_000., 2_600.],
        influence_m: 210.,
        site_preference: UrbanSitePreference::Waterfront,
        roles: &[EconomicRole::Freight, EconomicRole::Provision],
        requires_craft: false,
    },
    HotspotSpec {
        kind: HotspotKind::Scriptorium,
        label: "scriptorium",
        area_m2: [800., 2_200.],
        influence_m: 200.,
        site_preference: UrbanSitePreference::HighGround,
        roles: &[EconomicRole::Learned],
        requires_craft: false,
    },
    HotspotSpec {
        kind: HotspotKind::CraftSanctum,
        label: "craft-sanctum",
        area_m2: [900., 2_500.],
        influence_m: 240.,
        site_preference: UrbanSitePreference::Central,
        roles: &[EconomicRole::Learned, EconomicRole::Workshops],
        requires_craft: true,
    },
    HotspotSpec {
        kind: HotspotKind::Watchhouse,
        label: "watchhouse",
        area_m2: [600., 1_400.],
        influence_m: 160.,
        site_preference: UrbanSitePreference::Edge,
        roles: &[EconomicRole::Households, EconomicRole::Freight],
        requires_craft: false,
    },
    HotspotSpec {
        kind: HotspotKind::Exchange,
        label: "exchange",
        area_m2: [1_000., 2_800.],
        influence_m: 230.,
        site_preference: UrbanSitePreference::Central,
        roles: &[EconomicRole::Market, EconomicRole::Freight],
        requires_craft: false,
    },
];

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
