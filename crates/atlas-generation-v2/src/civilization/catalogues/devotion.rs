//! Catalogue of faith devotions and tenets.
//!
//! Each item declares how its faiths behave (spreading propensity, vow tendency,
//! exclusiveness vs. syncretism, and funerary rite affinity) and, for the devotions no
//! craft gives rise to, what ground draws a people to them.
use super::PointGround;
use crate::{
    chance::Chance,
    civilization::peoples::{Devotion, Rite},
    crafts::Craft,
};
use atlas_catalogue::{
    Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Inputs, Span, Weighed,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Least presence of a craft in a people's ground for its devotion to be the people's own.
const CRAFT_DEVOTION_PRESENCE: f64 = 0.20;

/// One [`Devotion`] of [`DEVOTIONS`].
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevotionFacts {
    #[serde(flatten)]
    pub entry: Entry<Devotion>,
    /// Propensity for a faith of this devotion to spread across cultural borders (0..=1).
    pub spreading_propensity: f64,
    /// Propensity for its faithful to keep the vow that raises hallowed wards (0..=1).
    /// `Devotion::Walk` is always 1.0 (invariant consumed by `magic-hallowed`).
    pub vow_propensity: f64,
    /// Exclusiveness (0 = highly syncretic, 1 = exclusive): governs whether an overlapping
    /// spreading faith blends into a syncretic faith or displaces local ancestral worship.
    pub exclusiveness: f64,
    /// Funerary rite naturally aligned with this devotion.
    pub rite_affinity: Rite,
    /// What draws a people to it where no craft decides; none for a craft's devotion.
    pub ground: Option<DevotionDraw>,
}
/// What draws a people without a strong craft to a devotion: a base, more with woodland,
/// with open high sky and with fertile wet land.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevotionDraw {
    /// What the devotion weighs on any ground.
    pub base: f64,
    /// What each unit of woodland cover adds.
    pub woodland: f64,
    /// What each unit of open sky adds: unwooded land, the more open the higher it
    /// stands (see [`DevotionGround::open_sky`]).
    pub open_sky: f64,
    /// What each unit of fertile land adds: wet land and floodplain (see
    /// [`DevotionGround::fertile_land`]).
    pub fertile_land: f64,
}
/// Height above the sea, in metres, at which unwooded land's sky counts wholly open.
const OPEN_SKY_HEIGHT_M: f64 = 1_200.;
/// The least openness, nought to one, the sky over low unwooded land keeps.
const OPEN_SKY_LEAST: f64 = 0.2;
/// What each unit of moisture adds to how fertile a people's land counts.
const FERTILE_PER_MOISTURE: f64 = 0.7;
/// What each unit of floodplain share adds to how fertile a people's land counts.
const FERTILE_PER_FLOODPLAIN: f64 = 2.;
/// The least and the most a people's land counts fertile.
const FERTILE_LAND: Span = Span::new(0.2, 1.2);

/// What a people's ground brings to the choice of a devotion no craft decides.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DevotionGround {
    /// Woodland cover of its land, nought to one.
    pub woodland: f64,
    /// Height of its land above the sea, in metres.
    pub height_m: f64,
    /// Moisture of its land, nought to one.
    pub moisture: f64,
    /// Share of its land under a river's floods, nought to one.
    pub floodplain: f64,
}
impl DevotionGround {
    pub fn new(g: &PointGround) -> Self {
        Self {
            woodland: g.woodland,
            height_m: g.height_m,
            moisture: g.moisture,
            floodplain: g.floodplain,
        }
    }
    /// How open the sky over the land is: its unwooded share, scaled by its height up to
    /// [`OPEN_SKY_HEIGHT_M`] and never below [`OPEN_SKY_LEAST`] of it; nought to one.
    pub fn open_sky(&self) -> f64 {
        (1. - self.woodland) * (self.height_m / OPEN_SKY_HEIGHT_M).clamp(OPEN_SKY_LEAST, 1.)
    }
    /// How fertile and wet the land counts, from its moisture and floodplain, within
    /// [`FERTILE_LAND`].
    pub fn fertile_land(&self) -> f64 {
        (self.moisture * FERTILE_PER_MOISTURE + self.floodplain * FERTILE_PER_FLOODPLAIN)
            .clamp(FERTILE_LAND.low, FERTILE_LAND.high)
    }
}
impl Inputs for DevotionGround {
    fn typical() -> Self {
        Self::new(&PointGround::default())
    }
}
impl DevotionFacts {
    /// The craft that gives rise to this devotion, if any.
    pub fn source_craft(&self) -> Option<Craft> {
        Craft::ALL
            .into_iter()
            .find(|&c| Devotion::of(c) == self.entry.key)
    }
    /// Whether a faith of this devotion keeps the vow that raises hallowed wards.
    /// `Devotion::Walk` is always vowed (`vow_propensity == 1.0`).
    pub fn draws_vow(&self, draw: Chance, key: f64) -> bool {
        self.vow_propensity >= 1.0 || draw.unit([key, 23.]) < self.vow_propensity
    }
}
impl Weighed<DevotionGround> for DevotionFacts {
    fn weight(&self, g: &DevotionGround) -> f64 {
        let Some(d) = &self.ground else {
            return 0.;
        };
        d.base
            + d.woodland * g.woodland
            + d.open_sky * g.open_sky()
            + d.fertile_land * g.fertile_land()
    }
}
impl CatalogueItem for DevotionFacts {
    type Key = Devotion;
    fn entry(&self) -> &Entry<Devotion> {
        &self.entry
    }
}
impl CatalogueKey for Devotion {
    type Item = DevotionFacts;
    fn catalogue() -> &'static Catalogue<DevotionFacts> {
        &DEVOTIONS
    }
}
impl Closed for Devotion {
    const KEYS: &'static [Self] = &Self::ALL;
    fn ordinal(self) -> usize {
        self as usize
    }
}
impl Devotion {
    /// The devotion grounded in `ground`: the devotion of its strongest craft where that
    /// craft is present enough, otherwise one drawn by woodland, sky and fertile land.
    pub fn choose_for_ground(ground: &PointGround, draw: Chance, key: f64) -> Devotion {
        let best_craft = Craft::ALL
            .into_iter()
            .filter(|&c| c != Craft::Hallowed)
            .map(|c| (c, ground.crafts[c.ordinal()]))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((craft, _)) = best_craft.filter(|&(_, s)| s >= CRAFT_DEVOTION_PRESENCE) {
            return Devotion::of(craft);
        }
        draw.item(&DEVOTIONS, [key, 17.], &DevotionGround::new(ground))
            .map_or(Devotion::Ancestors, CatalogueItem::key)
    }
}

pub static DEVOTIONS: Catalogue<DevotionFacts> = Catalogue {
    id: "devotion",
    name: "Devotions",
    about: "What a people's faith turns toward: a craft its ground holds, or its ancestors, \
            the sky or the land. Each says how its faiths spread, vow and blend.",
    items: &[
        DevotionFacts {
            entry: Entry::new(Devotion::Hearth, "Hearth")
                .about("Devotion to Fire's carried hearth."),
            spreading_propensity: 0.65,
            vow_propensity: 0.45,
            exclusiveness: 0.65,
            rite_affinity: Rite::Pyre,
            ground: None,
        },
        DevotionFacts {
            entry: Entry::new(Devotion::Memory, "Memory").about("Devotion to Aurora's held past."),
            spreading_propensity: 0.55,
            vow_propensity: 0.35,
            exclusiveness: 0.50,
            rite_affinity: Rite::Ice,
            ground: None,
        },
        DevotionFacts {
            entry: Entry::new(Devotion::Deep, "Deep").about("Devotion to Pressure's deep water."),
            spreading_propensity: 0.45,
            vow_propensity: 0.25,
            exclusiveness: 0.45,
            rite_affinity: Rite::Burial,
            ground: None,
        },
        DevotionFacts {
            entry: Entry::new(Devotion::Witness, "Witness")
                .about("Devotion to Salt's unforgetting brine."),
            spreading_propensity: 0.60,
            vow_propensity: 0.50,
            exclusiveness: 0.70,
            rite_affinity: Rite::Salt,
            ground: None,
        },
        DevotionFacts {
            entry: Entry::new(Devotion::Grove, "Grove")
                .about("Devotion to Greenwood's tended ground."),
            spreading_propensity: 0.40,
            vow_propensity: 0.30,
            exclusiveness: 0.35,
            rite_affinity: Rite::Burial,
            ground: None,
        },
        DevotionFacts {
            entry: Entry::new(Devotion::Threshold, "Threshold")
                .about("Devotion to Veil's kept doors."),
            spreading_propensity: 0.70,
            vow_propensity: 0.30,
            exclusiveness: 0.40,
            rite_affinity: Rite::Exposure,
            ground: None,
        },
        DevotionFacts {
            entry: Entry::new(Devotion::Walk, "Walk")
                .about("Devotion to Hallowed's maintained routes; its faithful always vow."),
            spreading_propensity: 0.85,
            vow_propensity: 1.0,
            exclusiveness: 0.80,
            rite_affinity: Rite::Burial,
            ground: None,
        },
        DevotionFacts {
            entry: Entry::new(Devotion::Ancestors, "Ancestors"),
            spreading_propensity: 0.25,
            vow_propensity: 0.15,
            exclusiveness: 0.30,
            rite_affinity: Rite::Burial,
            ground: Some(DevotionDraw {
                base: 0.55,
                woodland: 0.35,
                open_sky: 0.,
                fertile_land: 0.,
            }),
        },
        DevotionFacts {
            entry: Entry::new(Devotion::Sky, "Sky"),
            spreading_propensity: 0.75,
            vow_propensity: 0.40,
            exclusiveness: 0.65,
            rite_affinity: Rite::Exposure,
            ground: Some(DevotionDraw {
                base: 0.35,
                woodland: 0.,
                open_sky: 0.65,
                fertile_land: 0.,
            }),
        },
        DevotionFacts {
            entry: Entry::new(Devotion::Land, "Land"),
            spreading_propensity: 0.35,
            vow_propensity: 0.20,
            exclusiveness: 0.25,
            rite_affinity: Rite::Burial,
            ground: Some(DevotionDraw {
                base: 0.40,
                woodland: 0.,
                open_sky: 0.,
                fertile_land: 0.55,
            }),
        },
    ],
};
