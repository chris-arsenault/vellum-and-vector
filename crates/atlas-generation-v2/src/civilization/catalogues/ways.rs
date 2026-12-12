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
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Weighed};
use serde::Serialize;

/// One [`Living`] way of [`LIVINGS`].
#[derive(Debug, Serialize)]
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
#[derive(Debug, Serialize)]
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
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GovernanceDraw {
    pub base: f64,
    pub patterns: &'static [(Pattern, f64)],
    pub urbanism: f64,
    pub seafaring: f64,
    /// Per unit of a people's closedness (one less its openness).
    pub closedness: f64,
}
/// What a people brings to the choice of its governance.
pub struct GovernanceGround {
    pub pattern: Pattern,
    pub urbanism: f64,
    pub seafaring: f64,
    pub openness: f64,
    /// The form its kind leans to.
    pub default: Governance,
}
/// What a people's own kind adds to the form it leans to.
const DEFAULT_GOVERNANCE_PULL: f64 = 0.45;
/// How sharply the strongest draw wins: weights are the draw raised to this power, so a
/// form drawn half again as strongly is taken about five times as often.
const GOVERNANCE_SHARPNESS: i32 = 4;

impl Weighed<GovernanceGround> for GovernanceFacts {
    fn weight(&self, g: &GovernanceGround) -> f64 {
        let d = &self.draw;
        let pattern = d
            .patterns
            .iter()
            .find(|(p, _)| *p == g.pattern)
            .map_or(0., |(_, w)| *w);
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
                patterns: &[(Pattern::Nucleated, 0.35)],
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
                patterns: &[(Pattern::Mobile, 0.8), (Pattern::Dispersed, 0.8)],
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
                patterns: &[(Pattern::Mobile, 1.15)],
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
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildingFacts {
    #[serde(flatten)]
    pub entry: Entry<Building>,
}
/// What a people's ground and ways bring to the choice of how it builds.
pub struct BuildingGround<'a> {
    pub ground: &'a PointGround,
    pub pattern: Pattern,
    /// How deeply the people practise Greenwood, nought to one.
    pub greenwood: f64,
    /// Whether its folk take to high stone country.
    pub alpine: bool,
}
impl Weighed<BuildingGround<'_>> for BuildingFacts {
    /// Suitability on a `[0..2]` scale from materials to hand, climate, craft and how the
    /// people settle, sharpened by [`TRADITION_SHARPNESS`].
    fn weight(&self, b: &BuildingGround<'_>) -> f64 {
        let g = b.ground;
        let suits = match self.entry.key {
            Building::Hide if b.pattern == Pattern::Mobile => 1.95,
            Building::Hide => 0.,
            Building::Living if b.greenwood >= 0.35 => 0.55 + 1.3 * b.greenwood,
            Building::Living => 0.,
            Building::Stone => {
                let alpine = if b.alpine { 0.45 } else { 0. };
                0.30 + 0.95 * ((g.height_m - 350.) / 1_000.).clamp(0., 1.) + alpine
            }
            Building::Earth => 0.30 + 1.05 * ((0.60 - g.moisture) / 0.60).clamp(0., 1.),
            Building::Timber => 0.30 + 1.15 * g.woodland.clamp(0., 1.),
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
        },
        BuildingFacts {
            entry: Entry::new(Building::Timber, "Timber"),
        },
        BuildingFacts {
            entry: Entry::new(Building::Earth, "Earth").about("Rammed earth and mud brick."),
        },
        BuildingFacts {
            entry: Entry::new(Building::Hide, "Hide")
                .about("Tents and yurts a moving people carries."),
        },
        BuildingFacts {
            entry: Entry::new(Building::Living, "Living wood")
                .about("Houses grown from living trees by Greenwood practice."),
        },
    ],
};
impl Building {
    /// The tradition a people's ground and ways draw; timber where nothing suits.
    pub fn choose(ground: &BuildingGround<'_>, draw: Chance) -> Building {
        draw.item(&BUILDINGS, [41., 0.], ground)
            .map_or(Building::Timber, CatalogueItem::key)
    }
}

/// One funerary rite of [`RITES`], with the ground its dead are laid in.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RiteFacts {
    #[serde(flatten)]
    pub entry: Entry<Rite>,
    /// The title the rite's ground carries, where the place's own word does not say it.
    pub ground_title: Option<&'static str>,
    /// What the ground is, as its place's purpose records it.
    pub ground_purpose: &'static str,
}
/// What a people's ground, crafts and way of settling bring to the choice of its rite.
pub struct RiteGround<'a> {
    pub ground: &'a PointGround,
    pub pattern: Pattern,
    /// How deeply the people practises Salt, Aurora and Fire, nought to one each.
    pub salt: f64,
    pub aurora: f64,
    pub fire: f64,
}
impl Weighed<RiteGround<'_>> for RiteFacts {
    /// Suitability on a `[0..2]` scale from practised crafts, climate and mobility,
    /// sharpened by [`TRADITION_SHARPNESS`].
    fn weight(&self, r: &RiteGround<'_>) -> f64 {
        let g = r.ground;
        let mobile = r.pattern == Pattern::Mobile;
        let suits = match self.entry.key {
            Rite::Salt if r.salt >= 0.25 => 0.55 + 1.35 * r.salt,
            Rite::Salt => 0.,
            Rite::Ice if r.aurora >= 0.30 || g.winter_c < -12. => 0.50 + 1.30 * r.aurora.max(0.3),
            Rite::Ice => 0.,
            Rite::Pyre if r.fire >= 0.25 => 0.45 + 1.30 * r.fire,
            Rite::Pyre => 0.20 + 0.45 * g.woodland,
            Rite::Exposure if mobile && (g.winter_c < -5. || g.moisture < 0.35) => 1.25,
            Rite::Exposure => 0.15,
            Rite::Burial if mobile => 0.35,
            Rite::Burial => 0.70 + 0.30 * g.soil_fertility,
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
        },
        RiteFacts {
            entry: Entry::new(Rite::Pyre, "Pyre"),
            ground_title: Some("Burning Ground"),
            ground_purpose: "burning ground",
        },
        RiteFacts {
            entry: Entry::new(Rite::Salt, "Salt barrows")
                .about("The dead laid in brine barrows that Salt preserves."),
            ground_title: Some("Barrows"),
            ground_purpose: "salt barrows tended by rakers",
        },
        RiteFacts {
            entry: Entry::new(Rite::Ice, "Ice tombs")
                .about("The dead kept in charged ice that Aurora readers keep."),
            ground_title: Some("Ice Tombs"),
            ground_purpose: "ice tombs the readers keep",
        },
        RiteFacts {
            entry: Entry::new(Rite::Exposure, "Exposure")
                .about("The dead laid out on high ground."),
            ground_title: Some("Sky Field"),
            ground_purpose: "high ground where the dead are laid out",
        },
    ],
};
impl Rite {
    /// The rite a people's ground and crafts draw; burial where nothing suits.
    pub fn choose(ground: &RiteGround<'_>, draw: Chance) -> Rite {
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
        &BuildingGround {
            ground: g,
            pattern,
            greenwood: practised(Craft::Greenwood),
            alpine: folk.tolerates_alpine,
        },
        draw,
    );
    let rite = Rite::choose(
        &RiteGround {
            ground: g,
            pattern,
            salt: practised(Craft::Salt),
            aurora: practised(Craft::Aurora),
            fire: practised(Craft::Fire),
        },
        draw,
    );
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
