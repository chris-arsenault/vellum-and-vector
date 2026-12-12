//! Catalogues of regional place kinds and great works.
//!
//! Separates landmark facts (footprint sizing, World vs Region qualification, surface
//! clearing/excavation impact, burial-brine weights, the craft halls, and great-work
//! geographic anchors) from the placement process in [`crate::civilization::places`] and
//! [`crate::civilization::works`]. Palace and burial-ground titles live on the polity
//! form and funerary rite they belong to.
use crate::{
    civilization::{Form, Place, PlaceKind, Rite, Settlement, SettlementRole},
    crafts::{Craft, LandscapeKind},
};
use atlas_catalogue::{
    Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Span, Weighed,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Brine strength released into [`crate::crafts::BarrowCraft`] by each death-site origin.
///
/// Tended Salt-rite burial grounds accumulate moderate brine over generations; sudden mass
/// deaths on battlefields and catastrophe-destroyed cities release sharper surges.
pub const BURIAL_SALT_RITE_BRINE: f64 = 0.35;
pub const BATTLEFIELD_BRINE: f64 = 0.70;
pub const CATASTROPHE_RUIN_BRINE: f64 = 0.55;

/// How a landmark kind's footprint radius scales.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UrbanPlaceRole {
    /// Wonder-scale monument or strategic seat carrying a true city-scale reservation.
    MajorWork,
    /// Prominent urban POI acting as a route/focal anchor without carving a large void.
    Hotspot,
    /// Extractive, rural, or battlefield feature that remains outside urban reservations.
    Outskirt,
}

/// Preferred city-scale siting bias for an urban work or landmark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UrbanSitePreference {
    Central,
    HighGround,
    Waterfront,
    Edge,
}

/// Architectural compound silhouette of a city-scale major work (never a plain circle).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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

/// The hall a craft's town keeps: the place kinds that are craft halls carry one.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CraftHall {
    /// The settlement role whose towns keep the hall.
    pub role: SettlementRole,
    pub craft: Craft,
    /// The craft landscapes the hall is sited toward.
    pub media: &'static [LandscapeKind],
    pub purpose: &'static str,
}

/// One [`PlaceKind`] of [`PLACE_KINDS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlaceKindFacts {
    #[serde(flatten)]
    pub entry: Entry<PlaceKind>,
    /// The feature kind the place is published as.
    pub feature_kind: &'static str,
    /// The layer the place is shown on: a ruin is a settlement that was.
    pub layer: &'static str,
    pub extent: ExtentRule,
    pub world_scope: WorldScope,
    /// Whether this landmark strips vegetation/cover under its worked ground.
    pub clears_cover: bool,
    /// Whether this landmark cuts open-pit elevation earthworks by default.
    pub excavates: bool,
    /// Default burial-brine weight when this kind carries a mass-death record.
    pub death_brine: Option<f64>,
    /// How this kind is classified on a City map.
    pub urban_role: UrbanPlaceRole,
    /// True city-scale footprint area in square metres (never world-scale symbol ovals),
    /// from the least a poor town builds to the most a thriving one does.
    pub urban_area_m2: Span,
    /// Urban reach radius in metres across which this work draws traffic and prestige.
    pub urban_influence_m: f64,
    /// Preferred site character when sited or snapped inside a City map.
    pub site_preference: UrbanSitePreference,
    /// The compound silhouette its ground takes on a City map.
    pub footprint: CompoundFootprint,
    /// The craft hall this kind is, if it is one.
    pub hall: Option<CraftHall>,
}
impl PlaceKindFacts {
    /// Metres across the ground of a place of this kind serving `town`.
    pub fn extent_m(&self, town: &Settlement) -> f64 {
        self.extent.metres(town)
    }
}
impl CatalogueItem for PlaceKindFacts {
    type Key = PlaceKind;
    fn entry(&self) -> &Entry<PlaceKind> {
        &self.entry
    }
}
impl CatalogueKey for PlaceKind {
    type Item = PlaceKindFacts;
    fn catalogue() -> &'static Catalogue<PlaceKindFacts> {
        &PLACE_KINDS
    }
}
impl Closed for PlaceKind {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

/// A landmark outside city reservations, shown on the landmarks layer, with no craft hall.
const fn outskirt(
    entry: Entry<PlaceKind>,
    feature_kind: &'static str,
    extent: ExtentRule,
    world_scope: WorldScope,
) -> PlaceKindFacts {
    PlaceKindFacts {
        entry,
        feature_kind,
        layer: "landmarks",
        extent,
        world_scope,
        clears_cover: false,
        excavates: false,
        death_brine: None,
        urban_role: UrbanPlaceRole::Outskirt,
        urban_area_m2: Span::new(0., 0.),
        urban_influence_m: 0.,
        site_preference: UrbanSitePreference::Edge,
        footprint: CompoundFootprint::Precinct,
        hall: None,
    }
}
/// A landmark a city map reserves ground for, in the given role.
const fn civic(
    base: PlaceKindFacts,
    urban_role: UrbanPlaceRole,
    urban_area_m2: Span,
    urban_influence_m: f64,
    site_preference: UrbanSitePreference,
    footprint: CompoundFootprint,
) -> PlaceKindFacts {
    PlaceKindFacts {
        urban_role,
        urban_area_m2,
        urban_influence_m,
        site_preference,
        footprint,
        ..base
    }
}
/// A craft's hall, kept by a major seat's town of the hall's role; [`civic`] gives it its
/// city ground.
const fn hall(
    entry: Entry<PlaceKind>,
    feature_kind: &'static str,
    hall: CraftHall,
) -> PlaceKindFacts {
    PlaceKindFacts {
        hall: Some(hall),
        ..outskirt(
            entry,
            feature_kind,
            ExtentRule::TownScaled(2.0),
            WorldScope::MajorSeat,
        )
    }
}

use CompoundFootprint::{Bastion, Courtyard, Precinct, Quay};
use ExtentRule::{FixedM, TownScaled};
use UrbanPlaceRole::{Hotspot, MajorWork};
use UrbanSitePreference::{Central, HighGround, Waterfront};

pub static PLACE_KINDS: Catalogue<PlaceKindFacts> = Catalogue {
    id: "place-kind",
    name: "Regional places",
    about: "The places that make a country worth travelling, each kept for a purpose by those \
            who need it: how large each is, at which scales it shows and how a city map \
            reserves ground for it.",
    items: &[
        civic(
            outskirt(
                Entry::new(PlaceKind::Harbor, "Harbor"),
                "harbor",
                TownScaled(5.0),
                WorldScope::MajorSeat,
            ),
            MajorWork,
            Span::new(8_000., 30_000.),
            420.,
            Waterfront,
            Quay,
        ),
        PlaceKindFacts {
            clears_cover: true,
            excavates: true,
            ..outskirt(
                Entry::new(PlaceKind::Quarry, "Quarry"),
                "quarry",
                FixedM(400.0),
                WorldScope::DepositOrRegion,
            )
        },
        // Underground vein mines leave canopy intact; surface/placer workings clear and cut.
        outskirt(
            Entry::new(PlaceKind::Mine, "Mine"),
            "mine",
            FixedM(400.0),
            WorldScope::DepositOrRegion,
        ),
        civic(
            outskirt(
                Entry::new(PlaceKind::Sanctuary, "Sanctuary"),
                "sanctuary",
                TownScaled(6.0),
                WorldScope::Always,
            ),
            MajorWork,
            Span::new(6_000., 22_000.),
            380.,
            HighGround,
            Precinct,
        ),
        civic(
            outskirt(
                Entry::new(PlaceKind::Temple, "Temple"),
                "temple",
                TownScaled(3.0),
                WorldScope::Always,
            ),
            MajorWork,
            Span::new(4_500., 18_000.),
            340.,
            HighGround,
            Courtyard,
        ),
        outskirt(
            Entry::new(PlaceKind::Waystation, "Waystation"),
            "waystation",
            FixedM(150.0),
            WorldScope::RegionOnly,
        ),
        civic(
            outskirt(
                Entry::new(PlaceKind::MarketHall, "Market hall"),
                "market-hall",
                TownScaled(4.0),
                WorldScope::MajorSeat,
            ),
            Hotspot,
            Span::new(1_200., 3_500.),
            240.,
            Central,
            Courtyard,
        ),
        civic(
            outskirt(
                Entry::new(PlaceKind::FerryLanding, "Ferry landing"),
                "ferry-landing",
                TownScaled(2.0),
                WorldScope::RegionOnly,
            ),
            Hotspot,
            Span::new(600., 1_600.),
            180.,
            Waterfront,
            Quay,
        ),
        PlaceKindFacts {
            death_brine: Some(BURIAL_SALT_RITE_BRINE),
            ..outskirt(
                Entry::new(PlaceKind::BurialGround, "Burial ground"),
                "burial-ground",
                TownScaled(2.0),
                WorldScope::MajorSeat,
            )
        },
        civic(
            outskirt(
                Entry::new(PlaceKind::Academy, "Academy"),
                "academy",
                TownScaled(2.0),
                WorldScope::MajorSeat,
            ),
            Hotspot,
            Span::new(1_500., 3_500.),
            260.,
            HighGround,
            Courtyard,
        ),
        civic(
            hall(
                Entry::new(PlaceKind::ForgeHall, "Forge hall"),
                "forge-hall",
                CraftHall {
                    role: SettlementRole::Forge,
                    craft: Craft::Fire,
                    media: &[LandscapeKind::ActiveVein, LandscapeKind::CoreGravel],
                    purpose: "forges banked on live cores",
                },
            ),
            Hotspot,
            Span::new(1_000., 2_800.),
            220.,
            UrbanSitePreference::Edge,
            Courtyard,
        ),
        civic(
            hall(
                Entry::new(PlaceKind::IceArchive, "Ice archive"),
                "ice-archive",
                CraftHall {
                    role: SettlementRole::Archive,
                    craft: Craft::Aurora,
                    media: &[LandscapeKind::ChargedIce, LandscapeKind::MeltLine],
                    purpose: "an archive of the past held in charged ice, and its copyists",
                },
            ),
            Hotspot,
            Span::new(1_200., 3_000.),
            240.,
            HighGround,
            Courtyard,
        ),
        civic(
            hall(
                Entry::new(PlaceKind::SoundingStation, "Sounding station"),
                "sounding-station",
                CraftHall {
                    role: SettlementRole::Sounding,
                    craft: Craft::Pressure,
                    media: &[LandscapeKind::FogCoast, LandscapeKind::ShelteredWake],
                    purpose: "divers' sounding station and its news exchange",
                },
            ),
            Hotspot,
            Span::new(800., 2_200.),
            200.,
            Waterfront,
            Quay,
        ),
        civic(
            hall(
                Entry::new(PlaceKind::OathCourt, "Oath court"),
                "oath-court",
                CraftHall {
                    role: SettlementRole::OathCourt,
                    craft: Craft::Salt,
                    media: &[LandscapeKind::SaltPan, LandscapeKind::Sabkha],
                    purpose: "an oath court on tended pans, and its witnesses",
                },
            ),
            Hotspot,
            Span::new(1_000., 2_600.),
            220.,
            Central,
            Courtyard,
        ),
        civic(
            hall(
                Entry::new(PlaceKind::HealingSpring, "Healing spring"),
                "healing-spring",
                CraftHall {
                    role: SettlementRole::Grove,
                    craft: Craft::Greenwood,
                    media: &[LandscapeKind::WellMeadow, LandscapeKind::OasisChain],
                    purpose: "a healing spring its tenders keep",
                },
            ),
            Hotspot,
            Span::new(800., 2_400.),
            220.,
            Waterfront,
            Precinct,
        ),
        PlaceKindFacts {
            extent: FixedM(300.0),
            world_scope: WorldScope::Always,
            ..civic(
                hall(
                    Entry::new(PlaceKind::DoorHouse, "Door house"),
                    "door-house",
                    CraftHall {
                        role: SettlementRole::DoorPort,
                        craft: Craft::Veil,
                        media: &[LandscapeKind::Door],
                        purpose:
                            "the door house its keepers guard, with hostels on both approaches",
                    },
                ),
                Hotspot,
                Span::new(900., 2_500.),
                260.,
                Central,
                Precinct,
            )
        },
        civic(
            outskirt(
                Entry::new(PlaceKind::Palace, "Palace"),
                "palace",
                TownScaled(3.0),
                WorldScope::Always,
            ),
            MajorWork,
            Span::new(8_000., 32_000.),
            480.,
            HighGround,
            Courtyard,
        ),
        civic(
            outskirt(
                Entry::new(PlaceKind::Fortress, "Fortress"),
                "fortress",
                TownScaled(2.5),
                WorldScope::Always,
            ),
            MajorWork,
            Span::new(6_000., 26_000.),
            440.,
            HighGround,
            Bastion,
        ),
        PlaceKindFacts {
            death_brine: Some(BATTLEFIELD_BRINE),
            ..outskirt(
                Entry::new(PlaceKind::Battlefield, "Battlefield"),
                "battlefield",
                FixedM(2_500.0),
                WorldScope::Always,
            )
        },
        PlaceKindFacts {
            layer: "settlements",
            death_brine: Some(CATASTROPHE_RUIN_BRINE),
            ..outskirt(
                Entry::new(PlaceKind::Ruin, "Ruin"),
                "ruin",
                FixedM(1_200.0),
                WorldScope::Always,
            )
        },
        civic(
            outskirt(
                Entry::new(PlaceKind::GreatWork, "Great work"),
                "great-work",
                TownScaled(4.0),
                WorldScope::Always,
            ),
            MajorWork,
            Span::new(9_000., 35_000.),
            520.,
            Central,
            Precinct,
        ),
        PlaceKindFacts {
            clears_cover: true,
            site_preference: Waterfront,
            ..outskirt(
                Entry::new(PlaceKind::Dam, "Dam"),
                "dam",
                FixedM(400.0),
                WorldScope::Always,
            )
        },
    ],
};

/// What a great city must offer to raise a great work; where it does, the work weighs its
/// own `weight`, and elsewhere nothing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WorkRequirement {
    /// A city that serves this role.
    Role(SettlementRole),
    /// The capital of its realm.
    Capital,
    /// A city whose people build in stone or earth, with more than `least_relief_m`
    /// metres of local relief around it.
    #[serde(rename_all = "camelCase")]
    CliffStone { least_relief_m: f64 },
    /// A city near a lake whose people keep at least `least_faiths` faiths.
    #[serde(rename_all = "camelCase")]
    MultiFaithLake { least_faiths: usize },
    /// A city near a large river's floodplain.
    Floodplain,
    /// Any great city.
    AnyMajor,
}

/// Geographic anchor strategy for placing a great work near its sponsoring settlement.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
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
    CraftMedia {
        /// The craft whose landscapes the work faces.
        craft: Craft,
        /// The craft landscapes the work is anchored toward.
        media: &'static [LandscapeKind],
    },
}

/// A great-work archetype a great city may raise.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "kebab-case")]
pub enum GreatWork {
    FleetCradle,
    MoleLighthouse,
    IceLibrary,
    OathCourt,
    RootParliament,
    TwoDoors,
    Soundings,
    CourtPalace,
    CliffFace,
    LakeSanctuary,
    FloodStair,
    GreatTemple,
    CityWalls,
}
impl GreatWork {
    pub const ALL: [Self; 13] = [
        Self::FleetCradle,
        Self::MoleLighthouse,
        Self::IceLibrary,
        Self::OathCourt,
        Self::RootParliament,
        Self::TwoDoors,
        Self::Soundings,
        Self::CourtPalace,
        Self::CliffFace,
        Self::LakeSanctuary,
        Self::FloodStair,
        Self::GreatTemple,
        Self::CityWalls,
    ];
}

/// One great work of [`GREAT_WORKS`]; its name is the title it carries on the map.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GreatWorkFacts {
    #[serde(flatten)]
    pub entry: Entry<GreatWork>,
    pub purpose: &'static str,
    /// How often a city that may raise it does, beside the others it may raise.
    pub weight: f64,
    /// What a city must offer to raise it.
    pub requirement: WorkRequirement,
    pub anchor: WorkAnchor,
    /// Salience multiplier distinguishing wonders built in the same metropolis.
    pub prestige: f64,
}
/// What a great city offers the works it may raise.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkSite {
    /// The roles the city serves.
    pub functions: Vec<SettlementRole>,
    /// How many faiths its people keep.
    pub faiths: usize,
    /// Whether it is the capital of its realm.
    pub capital: bool,
    /// Whether its people build in stone or earth.
    pub stone: bool,
    /// Local relief around the city, in metres.
    pub relief_m: f64,
    /// Whether a lake lies within its reach.
    pub lake: bool,
    /// Whether a large river's floodplain lies within its reach.
    pub floodplain: bool,
}
impl WorkSite {
    pub fn new(
        town: &Settlement,
        capital: bool,
        stone: bool,
        relief_m: f64,
        lake: bool,
        floodplain: bool,
    ) -> Self {
        Self {
            functions: town.functions.clone(),
            faiths: town.community.faiths.len(),
            capital,
            stone,
            relief_m,
            lake,
            floodplain,
        }
    }
}
impl Inputs for WorkSite {
    fn typical() -> Self {
        Self {
            functions: vec![SettlementRole::Market, SettlementRole::Port],
            faiths: 1,
            capital: false,
            stone: true,
            relief_m: 80.,
            lake: false,
            floodplain: true,
        }
    }
}
impl Weighed<WorkSite> for GreatWorkFacts {
    fn weight(&self, s: &WorkSite) -> f64 {
        let allowed = match self.requirement {
            WorkRequirement::Role(role) => s.functions.contains(&role),
            WorkRequirement::Capital => s.capital,
            WorkRequirement::CliffStone { least_relief_m } => {
                s.stone && s.relief_m > least_relief_m
            }
            WorkRequirement::MultiFaithLake { least_faiths } => s.lake && s.faiths >= least_faiths,
            WorkRequirement::Floodplain => s.floodplain,
            WorkRequirement::AnyMajor => true,
        };
        if allowed {
            self.weight
        } else {
            0.
        }
    }
}
impl CatalogueItem for GreatWorkFacts {
    type Key = GreatWork;
    fn entry(&self) -> &Entry<GreatWork> {
        &self.entry
    }
}
impl CatalogueKey for GreatWork {
    type Item = GreatWorkFacts;
    fn catalogue() -> &'static Catalogue<GreatWorkFacts> {
        &GREAT_WORKS
    }
}
impl Closed for GreatWork {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}

pub static GREAT_WORKS: Catalogue<GreatWorkFacts> = Catalogue {
    id: "great-work",
    name: "Great works",
    about: "The wonders a great city raises, each where its ground or role allows and \
            anchored to the cliff, shore, river or craft landscape that gives it reason.",
    items: &[
        GreatWorkFacts {
            entry: Entry::new(GreatWork::FleetCradle, "Fleet Cradle"),
            purpose: "the fleet cradle, a shipyard on protected water",
            weight: 1.2,
            requirement: WorkRequirement::Role(SettlementRole::Port),
            anchor: WorkAnchor::CoastOrWater,
            prestige: 1.12,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::MoleLighthouse, "Mole"),
            purpose: "a great mole and lighthouse guarding the harbour",
            weight: 1.0,
            requirement: WorkRequirement::Role(SettlementRole::Port),
            anchor: WorkAnchor::CoastOrWater,
            prestige: 1.06,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::IceLibrary, "Ice Library"),
            purpose: "the great ice library",
            weight: 2.0,
            requirement: WorkRequirement::Role(SettlementRole::Archive),
            anchor: WorkAnchor::CraftMedia {
                craft: Craft::Aurora,
                media: &[LandscapeKind::ChargedIce, LandscapeKind::MeltLine],
            },
            prestige: 1.24,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::OathCourt, "Oath Court"),
            purpose: "the salt oath court of the realm",
            weight: 2.0,
            requirement: WorkRequirement::Role(SettlementRole::OathCourt),
            anchor: WorkAnchor::CraftMedia {
                craft: Craft::Salt,
                media: &[LandscapeKind::SaltPan, LandscapeKind::Sabkha],
            },
            prestige: 1.20,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::RootParliament, "Root Parliament"),
            purpose: "a root parliament over linked springs",
            weight: 2.0,
            requirement: WorkRequirement::Role(SettlementRole::Grove),
            anchor: WorkAnchor::CraftMedia {
                craft: Craft::Greenwood,
                media: &[LandscapeKind::WellMeadow, LandscapeKind::OasisChain],
            },
            prestige: 1.22,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::TwoDoors, "House of Two Doors"),
            purpose: "the guest house of two doors",
            weight: 2.0,
            requirement: WorkRequirement::Role(SettlementRole::DoorPort),
            anchor: WorkAnchor::CraftMedia {
                craft: Craft::Veil,
                media: &[LandscapeKind::Door],
            },
            prestige: 1.26,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::Soundings, "Soundings"),
            purpose: "sounding stations along the deep channel",
            weight: 1.5,
            requirement: WorkRequirement::Role(SettlementRole::Sounding),
            anchor: WorkAnchor::CraftMedia {
                craft: Craft::Pressure,
                media: &[LandscapeKind::FogCoast, LandscapeKind::ShelteredWake],
            },
            prestige: 1.16,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::CourtPalace, "Palace"),
            purpose: "a palace of the court",
            weight: 2.0,
            requirement: WorkRequirement::Capital,
            anchor: WorkAnchor::Seat,
            prestige: 1.28,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::CliffFace, "Face"),
            purpose: "a face carved into the cliffs above the city",
            weight: 1.0,
            requirement: WorkRequirement::CliffStone {
                least_relief_m: 150.,
            },
            anchor: WorkAnchor::SteepestCliff,
            prestige: 1.18,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::LakeSanctuary, "Lake Sanctuary"),
            purpose: "a lake sanctuary shared by several congregations",
            weight: 1.5,
            requirement: WorkRequirement::MultiFaithLake { least_faiths: 2 },
            anchor: WorkAnchor::LakeShore,
            prestige: 1.15,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::FloodStair, "Flood Stair"),
            purpose: "a flood-court stair over the river's plain",
            weight: 1.0,
            requirement: WorkRequirement::Floodplain,
            anchor: WorkAnchor::RiverFloodplain,
            prestige: 1.10,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::GreatTemple, "Great Temple"),
            purpose: "a great temple",
            weight: 0.8,
            requirement: WorkRequirement::AnyMajor,
            anchor: WorkAnchor::Seat,
            prestige: 1.14,
        },
        GreatWorkFacts {
            entry: Entry::new(GreatWork::CityWalls, "Walls"),
            purpose: "city walls of renown",
            weight: 0.6,
            requirement: WorkRequirement::AnyMajor,
            anchor: WorkAnchor::Seat,
            prestige: 1.04,
        },
    ],
};

/// The catalogue item a place was raised as, where its kind alone does not say: the great
/// work, the polity form whose seat a palace is, or the rite a burial ground keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Archetype {
    GreatWork(GreatWork),
    Palace(Form),
    Burial(Rite),
}
impl Archetype {
    /// What the place is, as its purpose records it.
    pub fn purpose(self) -> &'static str {
        match self {
            Self::GreatWork(w) => w.item().purpose,
            Self::Palace(f) => f.item().palace_purpose,
            Self::Burial(r) => r.item().ground_purpose,
        }
    }
    /// The title the place carries where its kind's own word would not say.
    pub fn title(self) -> Option<&'static str> {
        match self {
            Self::GreatWork(w) => Some(w.item().entry.name),
            Self::Palace(f) => Some(f.item().palace_title),
            Self::Burial(r) => r.item().ground_title,
        }
    }
}

/// Display title for a place where its kind's own word would not say.
pub fn place_title(p: &Place) -> Option<&'static str> {
    p.archetype.and_then(Archetype::title)
}
