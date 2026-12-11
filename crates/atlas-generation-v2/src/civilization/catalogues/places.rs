//! Declarative catalogue of regional landmarks, craft halls, and great works.
//!
//! Separates landmark facts (footprint sizing, World vs Region qualification, surface
//! clearing/excavation impact, burial-brine weights, palace/burial titles, and great-work
//! geographic anchors) from the placement process in [`crate::civilization::places`] and
//! [`crate::civilization::works`].
use crate::{
    civilization::{Form, Place, PlaceKind, Rite, Settlement, SettlementRole},
    crafts::{Craft, LandscapeKind},
};

/// Brine strength released into [`crate::crafts::BarrowCraft`] by each death-site origin.
///
/// Tended Salt-rite burial grounds accumulate moderate brine over generations; sudden mass
/// deaths on battlefields and catastrophe-destroyed cities release sharper surges.
pub const BURIAL_SALT_RITE_BRINE: f64 = 0.35;
pub const BATTLEFIELD_BRINE: f64 = 0.70;
pub const CATASTROPHE_RUIN_BRINE: f64 = 0.55;

/// How a landmark kind's footprint radius scales.
#[derive(Clone, Copy, Debug)]
pub enum ExtentRule {
    /// Scales as `factor * sqrt(census.unwrap_or(500))` metres.
    TownScaled(f64),
    /// Fixed footprint radius in metres independent of sponsoring town size.
    FixedM(f64),
}

impl ExtentRule {
    pub fn metres(self, town: &Settlement) -> f64 {
        match self {
            Self::TownScaled(factor) => factor * (town.census.unwrap_or(500) as f64).sqrt(),
            Self::FixedM(metres) => metres,
        }
    }
}

/// Which map scales qualify a landmark kind naturally (without count caps).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldScope {
    /// Story-bearing or strategic works shown at both World and Region scale.
    Always,
    /// Everyday civic/craft infrastructure: major seats on World, towns on Region.
    MajorSeat,
    /// Resource extraction: major deposits/mining seats on World, local workings on Region.
    DepositOrRegion,
    /// Local road and crossing texture populated during Region refinement.
    RegionOnly,
}

/// How a regional landmark appears inside a City map's urban program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrbanPlaceRole {
    /// Wonder-scale monument or strategic seat carrying a true city-scale reservation.
    MajorWork,
    /// Prominent urban POI acting as a route/focal anchor without carving a large void.
    Hotspot,
    /// Extractive, rural, or battlefield feature that remains outside urban reservations.
    Outskirt,
}

/// Preferred city-scale siting bias for an urban work or landmark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UrbanSitePreference {
    Central,
    HighGround,
    Waterfront,
    Edge,
}

/// Declarative specification for one [`PlaceKind`].
#[derive(Clone, Copy, Debug)]
pub struct PlaceKindSpec {
    pub kind: PlaceKind,
    pub name: &'static str,
    pub layer: &'static str,
    pub extent: ExtentRule,
    pub world_scope: WorldScope,
    /// Whether this landmark strips vegetation/cover under its worked ground.
    pub clears_cover: bool,
    /// Whether this landmark cuts open-pit elevation earthworks by default.
    pub excavates: bool,
    /// Default burial-brine weight when this kind carries a mass-death record.
    pub death_brine: Option<f64>,
    /// How this kind is classified on a City map (single source of truth for PlaceKind).
    pub urban_role: UrbanPlaceRole,
    /// True city-scale footprint range `[min, max]` in square metres (never world-scale symbol ovals).
    pub urban_area_m2: [f64; 2],
    /// Urban reach radius in metres across which this work draws traffic and prestige.
    pub urban_influence_m: f64,
    /// Preferred site character when sited or snapped inside a City map.
    pub site_preference: UrbanSitePreference,
}

pub const PLACE_SPECS: &[PlaceKindSpec] = &[
    PlaceKindSpec {
        kind: PlaceKind::Harbor,
        name: "harbor",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(5.0),
        world_scope: WorldScope::MajorSeat,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::MajorWork,
        urban_area_m2: [8_000., 30_000.],
        urban_influence_m: 420.,
        site_preference: UrbanSitePreference::Waterfront,
    },
    PlaceKindSpec {
        kind: PlaceKind::Quarry,
        name: "quarry",
        layer: "landmarks",
        extent: ExtentRule::FixedM(400.0),
        world_scope: WorldScope::DepositOrRegion,
        clears_cover: true,
        excavates: true,
        death_brine: None,
        urban_role: UrbanPlaceRole::Outskirt,
        urban_area_m2: [0., 0.],
        urban_influence_m: 0.,
        site_preference: UrbanSitePreference::Edge,
    },
    PlaceKindSpec {
        kind: PlaceKind::Mine,
        name: "mine",
        layer: "landmarks",
        extent: ExtentRule::FixedM(400.0),
        world_scope: WorldScope::DepositOrRegion,
        // Underground vein mines leave canopy intact; surface/placer workings clear and cut.
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Outskirt,
        urban_area_m2: [0., 0.],
        urban_influence_m: 0.,
        site_preference: UrbanSitePreference::Edge,
    },
    PlaceKindSpec {
        kind: PlaceKind::Sanctuary,
        name: "sanctuary",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(6.0),
        world_scope: WorldScope::Always,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::MajorWork,
        urban_area_m2: [6_000., 22_000.],
        urban_influence_m: 380.,
        site_preference: UrbanSitePreference::HighGround,
    },
    PlaceKindSpec {
        kind: PlaceKind::Temple,
        name: "temple",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(3.0),
        world_scope: WorldScope::Always,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::MajorWork,
        urban_area_m2: [4_500., 18_000.],
        urban_influence_m: 340.,
        site_preference: UrbanSitePreference::HighGround,
    },
    PlaceKindSpec {
        kind: PlaceKind::Waystation,
        name: "waystation",
        layer: "landmarks",
        extent: ExtentRule::FixedM(150.0),
        world_scope: WorldScope::RegionOnly,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Outskirt,
        urban_area_m2: [0., 0.],
        urban_influence_m: 0.,
        site_preference: UrbanSitePreference::Edge,
    },
    PlaceKindSpec {
        kind: PlaceKind::MarketHall,
        name: "market-hall",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(4.0),
        world_scope: WorldScope::MajorSeat,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Hotspot,
        urban_area_m2: [1_200., 3_500.],
        urban_influence_m: 240.,
        site_preference: UrbanSitePreference::Central,
    },
    PlaceKindSpec {
        kind: PlaceKind::FerryLanding,
        name: "ferry-landing",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(2.0),
        world_scope: WorldScope::RegionOnly,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Hotspot,
        urban_area_m2: [600., 1_600.],
        urban_influence_m: 180.,
        site_preference: UrbanSitePreference::Waterfront,
    },
    PlaceKindSpec {
        kind: PlaceKind::BurialGround,
        name: "burial-ground",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(2.0),
        world_scope: WorldScope::MajorSeat,
        clears_cover: false,
        excavates: false,
        death_brine: Some(BURIAL_SALT_RITE_BRINE),
        urban_role: UrbanPlaceRole::Outskirt,
        urban_area_m2: [0., 0.],
        urban_influence_m: 0.,
        site_preference: UrbanSitePreference::Edge,
    },
    PlaceKindSpec {
        kind: PlaceKind::Academy,
        name: "academy",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(2.0),
        world_scope: WorldScope::MajorSeat,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Hotspot,
        urban_area_m2: [1_500., 3_500.],
        urban_influence_m: 260.,
        site_preference: UrbanSitePreference::HighGround,
    },
    PlaceKindSpec {
        kind: PlaceKind::ForgeHall,
        name: "forge-hall",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(2.0),
        world_scope: WorldScope::MajorSeat,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Hotspot,
        urban_area_m2: [1_000., 2_800.],
        urban_influence_m: 220.,
        site_preference: UrbanSitePreference::Edge,
    },
    PlaceKindSpec {
        kind: PlaceKind::IceArchive,
        name: "ice-archive",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(2.0),
        world_scope: WorldScope::MajorSeat,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Hotspot,
        urban_area_m2: [1_200., 3_000.],
        urban_influence_m: 240.,
        site_preference: UrbanSitePreference::HighGround,
    },
    PlaceKindSpec {
        kind: PlaceKind::SoundingStation,
        name: "sounding-station",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(2.0),
        world_scope: WorldScope::MajorSeat,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Hotspot,
        urban_area_m2: [800., 2_200.],
        urban_influence_m: 200.,
        site_preference: UrbanSitePreference::Waterfront,
    },
    PlaceKindSpec {
        kind: PlaceKind::OathCourt,
        name: "oath-court",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(2.0),
        world_scope: WorldScope::MajorSeat,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Hotspot,
        urban_area_m2: [1_000., 2_600.],
        urban_influence_m: 220.,
        site_preference: UrbanSitePreference::Central,
    },
    PlaceKindSpec {
        kind: PlaceKind::HealingSpring,
        name: "healing-spring",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(2.0),
        world_scope: WorldScope::MajorSeat,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Hotspot,
        urban_area_m2: [800., 2_400.],
        urban_influence_m: 220.,
        site_preference: UrbanSitePreference::Waterfront,
    },
    PlaceKindSpec {
        kind: PlaceKind::DoorHouse,
        name: "door-house",
        layer: "landmarks",
        extent: ExtentRule::FixedM(300.0),
        world_scope: WorldScope::Always,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Hotspot,
        urban_area_m2: [900., 2_500.],
        urban_influence_m: 260.,
        site_preference: UrbanSitePreference::Central,
    },
    PlaceKindSpec {
        kind: PlaceKind::Palace,
        name: "palace",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(3.0),
        world_scope: WorldScope::Always,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::MajorWork,
        urban_area_m2: [8_000., 32_000.],
        urban_influence_m: 480.,
        site_preference: UrbanSitePreference::HighGround,
    },
    PlaceKindSpec {
        kind: PlaceKind::Fortress,
        name: "fortress",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(2.5),
        world_scope: WorldScope::Always,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::MajorWork,
        urban_area_m2: [6_000., 26_000.],
        urban_influence_m: 440.,
        site_preference: UrbanSitePreference::HighGround,
    },
    PlaceKindSpec {
        kind: PlaceKind::Battlefield,
        name: "battlefield",
        layer: "landmarks",
        extent: ExtentRule::FixedM(2_500.0),
        world_scope: WorldScope::Always,
        clears_cover: false,
        excavates: false,
        death_brine: Some(BATTLEFIELD_BRINE),
        urban_role: UrbanPlaceRole::Outskirt,
        urban_area_m2: [0., 0.],
        urban_influence_m: 0.,
        site_preference: UrbanSitePreference::Edge,
    },
    PlaceKindSpec {
        kind: PlaceKind::Ruin,
        name: "ruin",
        layer: "settlements",
        extent: ExtentRule::FixedM(1_200.0),
        world_scope: WorldScope::Always,
        clears_cover: false,
        excavates: false,
        death_brine: Some(CATASTROPHE_RUIN_BRINE),
        urban_role: UrbanPlaceRole::Outskirt,
        urban_area_m2: [0., 0.],
        urban_influence_m: 0.,
        site_preference: UrbanSitePreference::Edge,
    },
    PlaceKindSpec {
        kind: PlaceKind::GreatWork,
        name: "great-work",
        layer: "landmarks",
        extent: ExtentRule::TownScaled(4.0),
        world_scope: WorldScope::Always,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::MajorWork,
        urban_area_m2: [9_000., 35_000.],
        urban_influence_m: 520.,
        site_preference: UrbanSitePreference::Central,
    },
    PlaceKindSpec {
        kind: PlaceKind::Dam,
        name: "dam",
        layer: "landmarks",
        extent: ExtentRule::FixedM(400.0),
        world_scope: WorldScope::Always,
        clears_cover: true,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Outskirt,
        urban_area_m2: [0., 0.],
        urban_influence_m: 0.,
        site_preference: UrbanSitePreference::Waterfront,
    },
];

pub fn place_spec(kind: PlaceKind) -> &'static PlaceKindSpec {
    PLACE_SPECS
        .iter()
        .find(|s| s.kind == kind)
        .expect("every PlaceKind has a PlaceKindSpec entry")
}

/// Declarative specification for one craft's regional hall.
#[derive(Clone, Copy, Debug)]
pub struct CraftHallSpec {
    pub role: SettlementRole,
    pub kind: PlaceKind,
    pub craft: Craft,
    pub media: &'static [LandscapeKind],
    pub purpose: &'static str,
}

pub const CRAFT_HALLS: &[CraftHallSpec] = &[
    CraftHallSpec {
        role: SettlementRole::Forge,
        kind: PlaceKind::ForgeHall,
        craft: Craft::Fire,
        media: &[LandscapeKind::ActiveVein, LandscapeKind::CoreGravel],
        purpose: "forges banked on live cores",
    },
    CraftHallSpec {
        role: SettlementRole::Archive,
        kind: PlaceKind::IceArchive,
        craft: Craft::Aurora,
        media: &[LandscapeKind::ChargedIce, LandscapeKind::MeltLine],
        purpose: "an archive of the past held in charged ice, and its copyists",
    },
    CraftHallSpec {
        role: SettlementRole::Sounding,
        kind: PlaceKind::SoundingStation,
        craft: Craft::Pressure,
        media: &[LandscapeKind::FogCoast, LandscapeKind::ShelteredWake],
        purpose: "divers' sounding station and its news exchange",
    },
    CraftHallSpec {
        role: SettlementRole::OathCourt,
        kind: PlaceKind::OathCourt,
        craft: Craft::Salt,
        media: &[LandscapeKind::SaltPan, LandscapeKind::Sabkha],
        purpose: "an oath court on tended pans, and its witnesses",
    },
    CraftHallSpec {
        role: SettlementRole::Grove,
        kind: PlaceKind::HealingSpring,
        craft: Craft::Greenwood,
        media: &[LandscapeKind::WellMeadow, LandscapeKind::OasisChain],
        purpose: "a healing spring its tenders keep",
    },
    CraftHallSpec {
        role: SettlementRole::DoorPort,
        kind: PlaceKind::DoorHouse,
        craft: Craft::Veil,
        media: &[LandscapeKind::Door],
        purpose: "the door house its keepers guard, with hostels on both approaches",
    },
];

/// Eligibility condition for a great-work archetype.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkRequirement {
    Role(SettlementRole),
    Capital,
    CliffStone,
    MultiFaithLake,
    Floodplain,
    AnyMajor,
}

/// Geographic anchor strategy for placing a great work near its sponsoring settlement.
#[derive(Clone, Copy, Debug)]
pub enum WorkAnchor {
    /// Near the town core on dry ground.
    Seat,
    /// Toward the steepest rising relief / cliff face around the town.
    SteepestCliff,
    /// On dry ground facing the nearest sea/coast or harbour water.
    CoastOrWater,
    /// On dry ground facing the nearest lake shore.
    LakeShore,
    /// On dry ground facing the nearest major river reach / floodplain.
    RiverFloodplain,
    /// Toward the nearest matching magic landscape medium.
    CraftMedia(Craft, &'static [LandscapeKind]),
}

/// Declarative specification for one great-work archetype (existing 13 archetypes).
#[derive(Clone, Copy, Debug)]
pub struct GreatWorkSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub purpose: &'static str,
    pub weight: f64,
    pub requirement: WorkRequirement,
    pub anchor: WorkAnchor,
    /// Salience multiplier distinguishing wonders built in the same metropolis.
    pub prestige: f64,
}

pub const GREAT_WORKS: &[GreatWorkSpec] = &[
    GreatWorkSpec {
        id: "fleet-cradle",
        title: "Fleet Cradle",
        purpose: "the fleet cradle, a shipyard on protected water",
        weight: 1.2,
        requirement: WorkRequirement::Role(SettlementRole::Port),
        anchor: WorkAnchor::CoastOrWater,
        prestige: 1.12,
    },
    GreatWorkSpec {
        id: "mole-lighthouse",
        title: "Mole",
        purpose: "a great mole and lighthouse guarding the harbour",
        weight: 1.0,
        requirement: WorkRequirement::Role(SettlementRole::Port),
        anchor: WorkAnchor::CoastOrWater,
        prestige: 1.06,
    },
    GreatWorkSpec {
        id: "ice-library",
        title: "Ice Library",
        purpose: "the great ice library",
        weight: 2.0,
        requirement: WorkRequirement::Role(SettlementRole::Archive),
        anchor: WorkAnchor::CraftMedia(
            Craft::Aurora,
            &[LandscapeKind::ChargedIce, LandscapeKind::MeltLine],
        ),
        prestige: 1.24,
    },
    GreatWorkSpec {
        id: "oath-court",
        title: "Oath Court",
        purpose: "the salt oath court of the realm",
        weight: 2.0,
        requirement: WorkRequirement::Role(SettlementRole::OathCourt),
        anchor: WorkAnchor::CraftMedia(
            Craft::Salt,
            &[LandscapeKind::SaltPan, LandscapeKind::Sabkha],
        ),
        prestige: 1.20,
    },
    GreatWorkSpec {
        id: "root-parliament",
        title: "Root Parliament",
        purpose: "a root parliament over linked springs",
        weight: 2.0,
        requirement: WorkRequirement::Role(SettlementRole::Grove),
        anchor: WorkAnchor::CraftMedia(
            Craft::Greenwood,
            &[LandscapeKind::WellMeadow, LandscapeKind::OasisChain],
        ),
        prestige: 1.22,
    },
    GreatWorkSpec {
        id: "two-doors",
        title: "House of Two Doors",
        purpose: "the guest house of two doors",
        weight: 2.0,
        requirement: WorkRequirement::Role(SettlementRole::DoorPort),
        anchor: WorkAnchor::CraftMedia(Craft::Veil, &[LandscapeKind::Door]),
        prestige: 1.26,
    },
    GreatWorkSpec {
        id: "soundings",
        title: "Soundings",
        purpose: "sounding stations along the deep channel",
        weight: 1.5,
        requirement: WorkRequirement::Role(SettlementRole::Sounding),
        anchor: WorkAnchor::CraftMedia(
            Craft::Pressure,
            &[LandscapeKind::FogCoast, LandscapeKind::ShelteredWake],
        ),
        prestige: 1.16,
    },
    GreatWorkSpec {
        id: "court-palace",
        title: "Palace",
        purpose: "a palace of the court",
        weight: 2.0,
        requirement: WorkRequirement::Capital,
        anchor: WorkAnchor::Seat,
        prestige: 1.28,
    },
    GreatWorkSpec {
        id: "cliff-face",
        title: "Face",
        purpose: "a face carved into the cliffs above the city",
        weight: 1.0,
        requirement: WorkRequirement::CliffStone,
        anchor: WorkAnchor::SteepestCliff,
        prestige: 1.18,
    },
    GreatWorkSpec {
        id: "lake-sanctuary",
        title: "Lake Sanctuary",
        purpose: "a lake sanctuary shared by several congregations",
        weight: 1.5,
        requirement: WorkRequirement::MultiFaithLake,
        anchor: WorkAnchor::LakeShore,
        prestige: 1.15,
    },
    GreatWorkSpec {
        id: "flood-stair",
        title: "Flood Stair",
        purpose: "a flood-court stair over the river's plain",
        weight: 1.0,
        requirement: WorkRequirement::Floodplain,
        anchor: WorkAnchor::RiverFloodplain,
        prestige: 1.10,
    },
    GreatWorkSpec {
        id: "great-temple",
        title: "Great Temple",
        purpose: "a great temple",
        weight: 0.8,
        requirement: WorkRequirement::AnyMajor,
        anchor: WorkAnchor::Seat,
        prestige: 1.14,
    },
    GreatWorkSpec {
        id: "city-walls",
        title: "Walls",
        purpose: "city walls of renown",
        weight: 0.6,
        requirement: WorkRequirement::AnyMajor,
        anchor: WorkAnchor::Seat,
        prestige: 1.04,
    },
];

/// Declarative palace title and purpose for each polity form.
pub fn palace_spec(form: Form) -> (&'static str, &'static str) {
    match form {
        Form::Kingdom => ("Palace", "the royal palace"),
        Form::Confederacy => (
            "Council Hall",
            "the council hall where the towns' delegates meet",
        ),
        Form::CityState | Form::League => (
            "Merchants' Hall",
            "the merchants' hall of the city's rulers",
        ),
        Form::TempleDomain => ("Temple Court", "the temple from which the domain is ruled"),
        Form::Khanate => ("Court", "the khan's winter court"),
        Form::Chiefdom => ("Hall", "the chief's hall"),
    }
}

/// Declarative burial-ground title and purpose for each funerary rite.
pub fn burial_spec(rite: Rite) -> (Option<&'static str>, &'static str) {
    match rite {
        Rite::Burial => (None, "burial ground"),
        Rite::Pyre => (Some("Burning Ground"), "burning ground"),
        Rite::Salt => (Some("Barrows"), "salt barrows tended by rakers"),
        Rite::Ice => (Some("Ice Tombs"), "ice tombs the readers keep"),
        Rite::Exposure => (Some("Sky Field"), "high ground where the dead are laid out"),
    }
}

/// Look up a great work specification from its recorded purpose text.
pub fn great_work_for_purpose(purpose: &str) -> Option<&'static GreatWorkSpec> {
    GREAT_WORKS.iter().find(|w| w.purpose == purpose)
}

/// Display title for a place where its kind's own word would not say.
pub fn place_title(p: &Place) -> Option<&'static str> {
    let purpose = p.purpose.as_str();
    match p.kind {
        PlaceKind::GreatWork => great_work_for_purpose(purpose)
            .map(|w| w.title)
            .or_else(|| {
                GREAT_WORKS
                    .iter()
                    .find(|w| purpose.contains(w.id))
                    .map(|w| w.title)
            }),
        PlaceKind::Palace => [
            Form::Kingdom,
            Form::Confederacy,
            Form::CityState,
            Form::TempleDomain,
            Form::Khanate,
            Form::Chiefdom,
        ]
        .into_iter()
        .map(palace_spec)
        .find(|(_, text)| *text == purpose)
        .map(|(title, _)| title),
        PlaceKind::BurialGround => [
            Rite::Burial,
            Rite::Pyre,
            Rite::Salt,
            Rite::Ice,
            Rite::Exposure,
        ]
        .into_iter()
        .map(burial_spec)
        .find(|(_, text)| *text == purpose)
        .and_then(|(title, _)| title),
        _ => None,
    }
}
