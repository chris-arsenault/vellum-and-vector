//! Declarative catalogues for cultural axes: [`Living`], [`Governance`], [`Building`],
//! [`Rite`], and [`Ways`] composition off the station lattice.
//!
//! Governance, building and rite items weigh themselves against a people's ground and
//! ways on commensurable scales grounded in [`PointGround`] and [`FolkKind`], and a
//! people draws each through [`Chance::item`].
use super::{folk::FolkKind, Living, PointGround};
use crate::{
    chance::Chance,
    civilization::peoples::{Building, Governance, Kinship, Pattern, Practice, Rite, Ways},
    crafts::Craft,
    ecology::{Habitat, Relief},
};
use atlas_catalogue::{
    added, level, Added, Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Level,
    Rise, Weighed,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One [`Living`] way of [`LIVINGS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LivingFacts {
    #[serde(flatten)]
    pub entry: Entry<Living>,
    /// People a square kilometre of ideal ground for this living supports.
    pub density_km2: f64,
    /// How far a share of a people living this way keeps it on the move, nought to one.
    pub mobile_weight: f64,
}
impl CatalogueItem for LivingFacts {
    type Key = Living;
    fn entry(&self) -> &Entry<Living> {
        &self.entry
    }
}
impl CatalogueKey for Living {
    type Item = LivingFacts;
    fn catalogue() -> &'static Catalogue<LivingFacts> {
        &LIVINGS
    }
}
impl Closed for Living {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
pub static LIVINGS: Catalogue<LivingFacts> = Catalogue {
    id: "living",
    name: "Ways of living",
    about: "The ways people get their living from the land, how many each feeds and how far \
            each keeps a people moving.",
    items: &[
        LivingFacts {
            entry: Entry::new(Living::Cultivation, "Cultivation"),
            density_km2: 70.,
            mobile_weight: 0.,
        },
        LivingFacts {
            entry: Entry::new(Living::Herding, "Herding"),
            density_km2: 8.,
            mobile_weight: 1.0,
        },
        LivingFacts {
            entry: Entry::new(Living::Fishing, "Fishing"),
            density_km2: 15.,
            mobile_weight: 0.,
        },
        LivingFacts {
            entry: Entry::new(Living::Foraging, "Foraging"),
            density_km2: 1.,
            mobile_weight: 0.75,
        },
        LivingFacts {
            entry: Entry::new(Living::Fungal, "Fungal beds"),
            density_km2: 45.,
            mobile_weight: 0.,
        },
    ],
};

impl LivingFacts {
    /// Off-lattice suitability (0..=1) of `ground` for this way of living.
    pub fn support(&self, g: &PointGround) -> f64 {
        if g.hard_unpeopled {
            return 0.;
        }
        match self.entry.key {
            Living::Cultivation => cultivation_support(g),
            Living::Herding => herding_support(g),
            Living::Fishing => fishing_support(g),
            Living::Foraging => foraging_support(g),
            Living::Fungal => fungal_support(g),
        }
    }
}

fn cultivation_support(g: &PointGround) -> f64 {
    if g.relief == Relief::Ice || g.mean_c < 2. || g.moisture < 0.22 {
        return 0.;
    }
    let warmth = ((g.mean_c - 2.) / 14.).clamp(0., 1.);
    let wet = ((g.moisture - 0.22) / 0.55).clamp(0., 1.);
    let level = (1. - (g.slope / 0.20).clamp(0., 1.))
        * (1. - ((g.height_m - 1_200.) / 1_400.).clamp(0., 1.));
    let bonus = 1. + 0.45 * g.floodplain.min(0.4) + 0.25 * g.soil_fertility;
    (warmth * wet * level * bonus).clamp(0., 1.)
}

fn herding_support(g: &PointGround) -> f64 {
    if g.relief == Relief::Ice || g.mean_c < -8. {
        return 0.;
    }
    let open = (1. - 0.75 * g.woodland).clamp(0.1, 1.);
    let wet = if g.moisture < 0.08 {
        0.
    } else if g.moisture < 0.55 {
        ((g.moisture - 0.08) / 0.30).clamp(0., 1.)
    } else {
        (1. - (g.moisture - 0.55) * 0.6).clamp(0.3, 1.)
    };
    let elev = (1. - ((g.height_m - 2_400.) / 1_200.).clamp(0., 1.)).max(0.);
    (open * wet * elev).clamp(0., 1.)
}

fn fishing_support(g: &PointGround) -> f64 {
    let water_access = (g.shore * 1.1 + g.river_access * 0.8 + g.lake * 1.2).clamp(0., 1.);
    if water_access <= 0.02 || g.relief == Relief::Ice {
        return 0.;
    }
    let mild = ((g.mean_c + 8.) / 16.).clamp(0.15, 1.);
    (water_access * mild).clamp(0., 1.)
}

fn foraging_support(g: &PointGround) -> f64 {
    if g.relief == Relief::Ice || g.moisture < 0.12 {
        return 0.;
    }
    let green = g.crafts[Craft::Greenwood.ordinal()];
    let bio = (0.25 + 0.65 * g.woodland + 0.45 * green).clamp(0., 1.);
    let wet = (g.moisture / 0.45).clamp(0.15, 1.);
    (bio * wet).clamp(0., 1.)
}

fn fungal_support(g: &PointGround) -> f64 {
    let mire = matches!(
        g.habitat,
        Some(
            Habitat::FungalForest
                | Habitat::FungalMire
                | Habitat::Bog
                | Habitat::Fen
                | Habitat::Swamp
        )
    );
    let moist = (g.moisture / 0.6).clamp(0., 1.);
    let salt_fire =
        (g.crafts[Craft::Fire.ordinal()] * 0.4 + g.crafts[Craft::Salt.ordinal()] * 0.3).min(0.4);
    let base = if mire {
        0.85
    } else {
        0.12 * moist * g.woodland + salt_fire
    };
    base.clamp(0., 1.)
}

/// One [`Governance`] form of [`GOVERNANCES`]: what it does to a people, and what draws
/// a people to it.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GovernanceFacts {
    #[serde(flatten)]
    pub entry: Entry<Governance>,
    pub openness_mod: f64,
    pub reach_mod: f64,
    /// Shift on settlement prosperity inequality (negative compresses toward communal parity).
    pub inequality_mod: f64,
    /// Workshop / manufactured-wares output multiplier.
    pub ware_mod: f64,
    /// Demand multiplier on arms and military gear.
    pub martial_demand: f64,
    /// What draws a people to the form.
    pub draw: GovernanceDraw,
}
/// What draws a people to a form of governance, on a `[0..2]` scale: a base, more for
/// some ways of settling, and more with urbanism, seafaring and a people's closedness.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GovernanceDraw {
    pub base: f64,
    /// What each way of settling adds to the draw where a people settles so.
    pub patterns: &'static [Added<Pattern>],
    pub urbanism: f64,
    pub seafaring: f64,
    /// Per unit of a people's closedness (one less its openness).
    pub closedness: f64,
}
/// What a people brings to the choice of its governance.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GovernanceGround {
    /// How it settles.
    pub pattern: Pattern,
    /// How much of it lives in towns, nought to one.
    pub urbanism: f64,
    /// How far it takes to the sea, nought to one.
    pub seafaring: f64,
    /// How open it is to strangers and their ways, nought to one.
    pub openness: f64,
    /// The form its kind leans to.
    pub default: Governance,
}
impl Inputs for GovernanceGround {
    fn typical() -> Self {
        Self {
            pattern: Pattern::Nucleated,
            urbanism: 0.3,
            seafaring: 0.2,
            openness: 0.5,
            default: Governance::Council,
        }
    }
}
/// What a people's own kind adds to the form it leans to.
const DEFAULT_GOVERNANCE_PULL: f64 = 0.45;
/// How sharply the strongest draw wins: weights are the draw raised to this power, so a
/// form drawn half again as strongly is taken about five times as often.
const GOVERNANCE_SHARPNESS: i32 = 4;

impl Weighed<GovernanceGround> for GovernanceFacts {
    fn weight(&self, g: &GovernanceGround) -> f64 {
        let d = &self.draw;
        let pattern = added(d.patterns, &g.pattern);
        let lean = if self.entry.key == g.default {
            DEFAULT_GOVERNANCE_PULL
        } else {
            0.
        };
        (d.base
            + pattern
            + d.urbanism * g.urbanism
            + d.seafaring * g.seafaring
            + d.closedness * (1. - g.openness)
            + lean)
            .max(0.)
            .powi(GOVERNANCE_SHARPNESS)
    }
}
impl CatalogueItem for GovernanceFacts {
    type Key = Governance;
    fn entry(&self) -> &Entry<Governance> {
        &self.entry
    }
}
impl CatalogueKey for Governance {
    type Item = GovernanceFacts;
    fn catalogue() -> &'static Catalogue<GovernanceFacts> {
        &GOVERNANCES
    }
}
impl Closed for Governance {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl Governance {
    /// The form a people draws, weighed by its ground; its kind's own form where nothing
    /// weighs.
    pub fn choose(ground: &GovernanceGround, draw: Chance) -> Governance {
        draw.item(&GOVERNANCES, [31., 0.], ground)
            .map_or(ground.default, CatalogueItem::key)
    }
}
const NO_DRAW: GovernanceDraw = GovernanceDraw {
    base: 0.,
    patterns: &[],
    urbanism: 0.,
    seafaring: 0.,
    closedness: 0.,
};
pub static GOVERNANCES: Catalogue<GovernanceFacts> = Catalogue {
    id: "governance",
    name: "Governance",
    about: "The forms a people governs itself by, what each does to its trade and reach, \
            and what draws a people to it.",
    items: &[
        GovernanceFacts {
            entry: Entry::new(Governance::Kingship, "Kingship"),
            openness_mod: 0.0,
            reach_mod: 1.0,
            inequality_mod: 0.15,
            ware_mod: 1.0,
            martial_demand: 1.35,
            draw: GovernanceDraw {
                base: 0.50,
                urbanism: 0.65,
                ..NO_DRAW
            },
        },
        GovernanceFacts {
            entry: Entry::new(Governance::Council, "Council"),
            openness_mod: 0.08,
            reach_mod: 0.85,
            inequality_mod: -0.18,
            ware_mod: 1.10,
            martial_demand: 0.80,
            draw: GovernanceDraw {
                base: 0.45,
                patterns: &[Added::new(Pattern::Nucleated, 0.35)],
                closedness: 0.35,
                ..NO_DRAW
            },
        },
        GovernanceFacts {
            entry: Entry::new(Governance::Merchants, "Merchant rule"),
            openness_mod: 0.15,
            reach_mod: 0.75,
            inequality_mod: 0.10,
            ware_mod: 1.30,
            martial_demand: 0.85,
            draw: GovernanceDraw {
                base: 0.25,
                urbanism: 0.9,
                seafaring: 0.75,
                ..NO_DRAW
            },
        },
        GovernanceFacts {
            entry: Entry::new(Governance::Temple, "Temple rule"),
            openness_mod: -0.08,
            reach_mod: 0.90,
            inequality_mod: 0.0,
            ware_mod: 0.95,
            martial_demand: 0.95,
            draw: GovernanceDraw {
                base: 0.35,
                closedness: 0.3,
                ..NO_DRAW
            },
        },
        GovernanceFacts {
            entry: Entry::new(Governance::Clans, "Clans"),
            openness_mod: -0.05,
            reach_mod: 0.70,
            inequality_mod: -0.08,
            ware_mod: 0.80,
            martial_demand: 1.15,
            draw: GovernanceDraw {
                base: 0.25,
                patterns: &[
                    Added::new(Pattern::Mobile, 0.8),
                    Added::new(Pattern::Dispersed, 0.8),
                ],
                ..NO_DRAW
            },
        },
        GovernanceFacts {
            entry: Entry::new(Governance::Khanate, "Khanate"),
            openness_mod: -0.05,
            reach_mod: 1.25,
            inequality_mod: 0.05,
            ware_mod: 0.65,
            martial_demand: 1.45,
            draw: GovernanceDraw {
                base: 0.15,
                patterns: &[Added::new(Pattern::Mobile, 1.15)],
                ..NO_DRAW
            },
        },
    ],
};

/// How sharply the best-suited building tradition and rite win: weights are their
/// `[0..2]` suitability raised to this power, so a tradition suited half again as well
/// is taken about eleven times as often.
const TRADITION_SHARPNESS: i32 = 6;

/// One building tradition of [`BUILDINGS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BuildingFacts {
    #[serde(flatten)]
    pub entry: Entry<Building>,
    /// What draws a people to build so.
    pub draw: BuildingDraw,
}
/// How well a building tradition suits a people, on a `[0..2]` scale before
/// [`TRADITION_SHARPNESS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BuildingDraw {
    /// Only a moving people builds so, and it suits them this well.
    #[serde(rename_all = "camelCase")]
    Moving { suits: f64 },
    /// Only a people practising Greenwood at least `least` deep builds so: `base`, plus
    /// `per_depth` for each unit of its depth.
    #[serde(rename_all = "camelCase")]
    Greenwood {
        least: f64,
        base: f64,
        per_depth: f64,
    },
    /// The material the ground offers: `base`, plus up to `most` as the ground's
    /// `measure` rises, plus `alpine` for a people at home in high stone country.
    #[serde(rename_all = "camelCase")]
    Ground {
        base: f64,
        measure: BuildingMeasure,
        rise: Rise,
        most: f64,
        alpine: f64,
    },
}
/// A measure of a people's ground that offers a building material.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BuildingMeasure {
    /// Height above the sea, in metres.
    HeightM,
    /// Moisture, nought to one.
    Moisture,
    /// Woodland cover, nought to one.
    Woodland,
}
/// What a people's ground and ways bring to the choice of how it builds.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BuildingGround {
    /// Height of its land above the sea, in metres.
    pub height_m: f64,
    /// Moisture of its land, nought to one.
    pub moisture: f64,
    /// Woodland cover of its land, nought to one.
    pub woodland: f64,
    /// How it settles.
    pub pattern: Pattern,
    /// How deeply it practises Greenwood, nought to one.
    pub greenwood: f64,
    /// Whether its folk take to high stone country.
    pub alpine: bool,
}
impl BuildingGround {
    pub fn new(g: &PointGround, pattern: Pattern, greenwood: f64, alpine: bool) -> Self {
        Self {
            height_m: g.height_m,
            moisture: g.moisture,
            woodland: g.woodland,
            pattern,
            greenwood,
            alpine,
        }
    }
}
impl Inputs for BuildingGround {
    fn typical() -> Self {
        Self::new(&PointGround::default(), Pattern::Nucleated, 0., false)
    }
}
impl Weighed<BuildingGround> for BuildingFacts {
    fn weight(&self, b: &BuildingGround) -> f64 {
        let suits = match self.draw {
            BuildingDraw::Moving { suits } if b.pattern == Pattern::Mobile => suits,
            BuildingDraw::Greenwood {
                least,
                base,
                per_depth,
            } if b.greenwood >= least => base + per_depth * b.greenwood,
            BuildingDraw::Moving { .. } | BuildingDraw::Greenwood { .. } => 0.,
            BuildingDraw::Ground {
                base,
                measure,
                rise,
                most,
                alpine,
            } => {
                let value = match measure {
                    BuildingMeasure::HeightM => b.height_m,
                    BuildingMeasure::Moisture => b.moisture,
                    BuildingMeasure::Woodland => b.woodland,
                };
                base + most * rise.of(value) + if b.alpine { alpine } else { 0. }
            }
        };
        suits.powi(TRADITION_SHARPNESS)
    }
}
impl CatalogueItem for BuildingFacts {
    type Key = Building;
    fn entry(&self) -> &Entry<Building> {
        &self.entry
    }
}
impl CatalogueKey for Building {
    type Item = BuildingFacts;
    fn catalogue() -> &'static Catalogue<BuildingFacts> {
        &BUILDINGS
    }
}
impl Closed for Building {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
pub static BUILDINGS: Catalogue<BuildingFacts> = Catalogue {
    id: "building",
    name: "Building traditions",
    about: "How a people builds, from the materials its ground offers and how it settles.",
    items: &[
        BuildingFacts {
            entry: Entry::new(Building::Stone, "Stone"),
            draw: BuildingDraw::Ground {
                base: 0.30,
                measure: BuildingMeasure::HeightM,
                rise: Rise::new(350., 1_000.),
                most: 0.95,
                alpine: 0.45,
            },
        },
        BuildingFacts {
            entry: Entry::new(Building::Timber, "Timber"),
            draw: BuildingDraw::Ground {
                base: 0.30,
                measure: BuildingMeasure::Woodland,
                rise: Rise::new(0., 1.),
                most: 1.15,
                alpine: 0.,
            },
        },
        BuildingFacts {
            entry: Entry::new(Building::Earth, "Earth").about("Rammed earth and mud brick."),
            draw: BuildingDraw::Ground {
                base: 0.30,
                measure: BuildingMeasure::Moisture,
                rise: Rise::new(0.60, -0.60),
                most: 1.05,
                alpine: 0.,
            },
        },
        BuildingFacts {
            entry: Entry::new(Building::Hide, "Hide")
                .about("Tents and yurts a moving people carries."),
            draw: BuildingDraw::Moving { suits: 1.95 },
        },
        BuildingFacts {
            entry: Entry::new(Building::Living, "Living wood")
                .about("Houses grown from living trees by Greenwood practice."),
            draw: BuildingDraw::Greenwood {
                least: 0.35,
                base: 0.55,
                per_depth: 1.3,
            },
        },
    ],
};
impl Building {
    /// The tradition a people's ground and ways draw; timber where nothing suits.
    pub fn choose(ground: &BuildingGround, draw: Chance) -> Building {
        draw.item(&BUILDINGS, [41., 0.], ground)
            .map_or(Building::Timber, CatalogueItem::key)
    }
}

/// One funerary rite of [`RITES`], with the ground its dead are laid in.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RiteFacts {
    #[serde(flatten)]
    pub entry: Entry<Rite>,
    /// The title the rite's ground carries, where the place's own word does not say it.
    pub ground_title: Option<&'static str>,
    /// What the ground is, as its place's purpose records it.
    pub ground_purpose: &'static str,
    /// What draws a people to the rite.
    pub draw: RiteDraw,
}
/// How well a rite suits a people, on a `[0..2]` scale before [`TRADITION_SHARPNESS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RiteDraw {
    /// Kept by a people practising `craft` at least `least` deep, or wintering colder
    /// than `or_winter_below_c`: `base`, plus `per_depth` for each unit of its depth,
    /// counted as at least `least`. Elsewhere it suits as `elsewhere`.
    #[serde(rename_all = "camelCase")]
    Craft {
        craft: Craft,
        least: f64,
        or_winter_below_c: Option<f64>,
        base: f64,
        per_depth: f64,
        elsewhere: Suit,
    },
    /// Kept by a moving people where winters are colder than `winter_below_c` or the
    /// ground drier than `moisture_below`, which it suits `suits` well. Elsewhere it
    /// suits as `elsewhere`.
    #[serde(rename_all = "camelCase")]
    HarshAndMoving {
        winter_below_c: f64,
        moisture_below: f64,
        suits: f64,
        elsewhere: Suit,
    },
    /// Kept by a settled people as `settled`; a moving people `moving` well.
    #[serde(rename_all = "camelCase")]
    Settled { settled: Suit, moving: f64 },
}
/// A suitability from a people's ground: `base`, plus `per_woodland` for each unit of
/// woodland cover and `per_fertility` for each unit of soil fertility.
#[derive(Clone, Copy, Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Suit {
    pub base: f64,
    pub per_woodland: f64,
    pub per_fertility: f64,
}
impl Suit {
    pub const NONE: Self = Self::flat(0.);
    pub const fn flat(base: f64) -> Self {
        Self {
            base,
            per_woodland: 0.,
            per_fertility: 0.,
        }
    }
    fn on(self, r: &RiteGround) -> f64 {
        self.base + self.per_woodland * r.woodland + self.per_fertility * r.soil_fertility
    }
}
/// What a people's ground, crafts and way of settling bring to the choice of its rite.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RiteGround {
    /// Mean winter temperature of its land, in °C.
    pub winter_c: f64,
    /// Moisture of its land, nought to one.
    pub moisture: f64,
    /// Woodland cover of its land, nought to one.
    pub woodland: f64,
    /// Soil fertility of its land, nought to one.
    pub soil_fertility: f64,
    /// How it settles.
    pub pattern: Pattern,
    /// How deeply it practises each craft; a craft it does not practise is left out.
    pub practised: Vec<Level<Craft>>,
}
impl RiteGround {
    pub fn new(g: &PointGround, pattern: Pattern, practised: Vec<Level<Craft>>) -> Self {
        Self {
            winter_c: g.winter_c,
            moisture: g.moisture,
            woodland: g.woodland,
            soil_fertility: g.soil_fertility,
            pattern,
            practised,
        }
    }
}
impl Inputs for RiteGround {
    fn typical() -> Self {
        Self::new(&PointGround::default(), Pattern::Nucleated, Vec::new())
    }
}
impl Weighed<RiteGround> for RiteFacts {
    fn weight(&self, r: &RiteGround) -> f64 {
        let mobile = r.pattern == Pattern::Mobile;
        let suits = match self.draw {
            RiteDraw::Craft {
                craft,
                least,
                or_winter_below_c,
                base,
                per_depth,
                elsewhere,
            } => {
                let depth = level(&r.practised, &craft);
                if depth >= least || or_winter_below_c.is_some_and(|c| r.winter_c < c) {
                    base + per_depth * depth.max(least)
                } else {
                    elsewhere.on(r)
                }
            }
            RiteDraw::HarshAndMoving {
                winter_below_c,
                moisture_below,
                suits,
                elsewhere,
            } => {
                if mobile && (r.winter_c < winter_below_c || r.moisture < moisture_below) {
                    suits
                } else {
                    elsewhere.on(r)
                }
            }
            RiteDraw::Settled { moving, .. } if mobile => moving,
            RiteDraw::Settled { settled, .. } => settled.on(r),
        };
        suits.powi(TRADITION_SHARPNESS)
    }
}
impl CatalogueItem for RiteFacts {
    type Key = Rite;
    fn entry(&self) -> &Entry<Rite> {
        &self.entry
    }
}
impl CatalogueKey for Rite {
    type Item = RiteFacts;
    fn catalogue() -> &'static Catalogue<RiteFacts> {
        &RITES
    }
}
impl Closed for Rite {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
pub static RITES: Catalogue<RiteFacts> = Catalogue {
    id: "rite",
    name: "Funerary rites",
    about: "How a people lays its dead to rest, and the ground it keeps for them.",
    items: &[
        RiteFacts {
            entry: Entry::new(Rite::Burial, "Burial"),
            ground_title: None,
            ground_purpose: "burial ground",
            draw: RiteDraw::Settled {
                settled: Suit {
                    base: 0.70,
                    per_woodland: 0.,
                    per_fertility: 0.30,
                },
                moving: 0.35,
            },
        },
        RiteFacts {
            entry: Entry::new(Rite::Pyre, "Pyre"),
            ground_title: Some("Burning Ground"),
            ground_purpose: "burning ground",
            draw: RiteDraw::Craft {
                craft: Craft::Fire,
                least: 0.25,
                or_winter_below_c: None,
                base: 0.45,
                per_depth: 1.30,
                elsewhere: Suit {
                    base: 0.20,
                    per_woodland: 0.45,
                    per_fertility: 0.,
                },
            },
        },
        RiteFacts {
            entry: Entry::new(Rite::Salt, "Salt barrows")
                .about("The dead laid in brine barrows that Salt preserves."),
            ground_title: Some("Barrows"),
            ground_purpose: "salt barrows tended by rakers",
            draw: RiteDraw::Craft {
                craft: Craft::Salt,
                least: 0.25,
                or_winter_below_c: None,
                base: 0.55,
                per_depth: 1.35,
                elsewhere: Suit::NONE,
            },
        },
        RiteFacts {
            entry: Entry::new(Rite::Ice, "Ice tombs")
                .about("The dead kept in charged ice that Aurora readers keep."),
            ground_title: Some("Ice Tombs"),
            ground_purpose: "ice tombs the readers keep",
            draw: RiteDraw::Craft {
                craft: Craft::Aurora,
                least: 0.30,
                or_winter_below_c: Some(-12.),
                base: 0.50,
                per_depth: 1.30,
                elsewhere: Suit::NONE,
            },
        },
        RiteFacts {
            entry: Entry::new(Rite::Exposure, "Exposure")
                .about("The dead laid out on high ground."),
            ground_title: Some("Sky Field"),
            ground_purpose: "high ground where the dead are laid out",
            draw: RiteDraw::HarshAndMoving {
                winter_below_c: -5.,
                moisture_below: 0.35,
                suits: 1.25,
                elsewhere: Suit::flat(0.15),
            },
        },
    ],
};
impl Rite {
    /// The rite a people's ground and crafts draw; burial where nothing suits.
    pub fn choose(ground: &RiteGround, draw: Chance) -> Rite {
        draw.item(&RITES, [51., 0.], ground)
            .map_or(Rite::Burial, CatalogueItem::key)
    }
}

/// Compose a complete [`Ways`] profile from a land's average [`PointGround`], its
/// [`FolkKind`], and keyed [`Chance`].
pub fn compose_ways(g: &PointGround, folk: &FolkKind, draw: Chance) -> Ways {
    let livings = compute_livings(g, folk, draw);
    let fishing = livings[Living::Fishing as usize];
    let (pattern, urbanism) = compute_settling(&livings, g.slope, folk, draw);
    let crafts = compute_practices(g, folk, draw);
    let practised = |c: Craft| crafts.iter().find(|p| p.craft == c).map_or(0., |p| p.depth);
    let seafaring = (g.shore * 1.8).min(1.) * (0.35 + fishing);
    let governance = Governance::choose(
        &GovernanceGround {
            pattern,
            urbanism,
            seafaring,
            openness: folk.openness,
            default: folk.default_governance,
        },
        draw,
    );
    let building = Building::choose(
        &BuildingGround::new(
            g,
            pattern,
            practised(Craft::Greenwood),
            folk.tolerates_alpine,
        ),
        draw,
    );
    let levels = crafts
        .iter()
        .map(|p| Level::new(p.craft, p.depth))
        .collect();
    let rite = Rite::choose(&RiteGround::new(g, pattern, levels), draw);
    Ways {
        livings,
        pattern,
        urbanism,
        governance,
        kinship: compute_kinship(pattern, draw),
        building,
        rite,
        terraces: g.slope > 0.06 && livings[Living::Cultivation as usize] > 0.30,
        irrigation: g.moisture < 0.75 && livings[Living::Cultivation as usize] > 0.30,
        seafaring,
        crafts,
    }
}

fn compute_livings(g: &PointGround, folk: &FolkKind, draw: Chance) -> [f64; 5] {
    let mut raw = [0.; 5];
    for (k, facts) in LIVINGS.iter().enumerate() {
        let lean = folk.living[k] * (0.4 * draw.signed([k as f64, 11.])).exp();
        let sup = facts.support(g);
        raw[k] = (sup * facts.density_km2 * lean + 0.02 * lean).max(0.);
    }
    let total: f64 = raw.iter().sum::<f64>().max(1e-9);
    raw.map(|v| v / total)
}

fn compute_settling(
    livings: &[f64; 5],
    slope: f64,
    folk: &FolkKind,
    draw: Chance,
) -> (Pattern, f64) {
    let mobile_share: f64 = LIVINGS
        .iter()
        .map(|l| livings[l.entry.key.ordinal()] * l.mobile_weight)
        .sum();
    let pattern = if mobile_share > 0.55 || (mobile_share > 0.35 && folk.urbanism < 0.45) {
        Pattern::Mobile
    } else if livings[Living::Fishing as usize] > 0.28 || slope < 0.10 {
        Pattern::Nucleated
    } else {
        Pattern::Dispersed
    };
    let base = match pattern {
        Pattern::Mobile => 0.04,
        Pattern::Dispersed => 0.10,
        _ => 0.18,
    };
    let urbanism =
        (base * (0.5 + folk.urbanism) * (0.35 * draw.signed([2., 13.])).exp()).clamp(0.02, 0.48);
    let final_pattern = if urbanism > 0.24 && pattern == Pattern::Nucleated {
        Pattern::Urban
    } else {
        pattern
    };
    (final_pattern, urbanism)
}

fn compute_practices(g: &PointGround, folk: &FolkKind, draw: Chance) -> Vec<Practice> {
    let mut out = vec![];
    for (slot, craft) in Craft::ALL.into_iter().enumerate() {
        if craft == Craft::Hallowed {
            continue;
        }
        let presence = g.crafts[slot];
        if presence < 0.08 {
            continue;
        }
        let affinity = folk.crafts[slot];
        let odds = ((0.25 + 2.2 * presence) * affinity).min(0.95);
        if draw.unit([6., slot as f64]) < odds {
            out.push(Practice {
                craft,
                depth: (presence.sqrt() * 1.4 * affinity).clamp(0.10, 1.0),
            });
        }
    }
    out
}

fn compute_kinship(pattern: Pattern, draw: Chance) -> Kinship {
    match pattern {
        Pattern::Mobile => Kinship::Clan,
        Pattern::Dispersed => Kinship::Lineage,
        Pattern::Urban => {
            if draw.unit([7., 1.]) < 0.55 {
                Kinship::Guild
            } else {
                Kinship::Household
            }
        }
        Pattern::Nucleated => {
            if draw.unit([7., 2.]) < 0.65 {
                Kinship::Household
            } else {
                Kinship::Lineage
            }
        }
    }
}
