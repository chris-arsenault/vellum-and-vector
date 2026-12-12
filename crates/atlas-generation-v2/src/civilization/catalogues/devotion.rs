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
use atlas_catalogue::{Catalogue, CatalogueItem, CatalogueKey, Closed, Entry, Weighed};
use serde::Serialize;

/// Least presence of a craft in a people's ground for its devotion to be the people's own.
const CRAFT_DEVOTION_PRESENCE: f64 = 0.20;

/// One [`Devotion`] of [`DEVOTIONS`].
#[derive(Debug, Serialize)]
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
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevotionDraw {
    pub base: f64,
    pub woodland: f64,
    pub open_sky: f64,
    pub fertile_land: f64,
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
impl Weighed<PointGround> for DevotionFacts {
    fn weight(&self, g: &PointGround) -> f64 {
        let Some(d) = &self.ground else {
            return 0.;
        };
        let open_sky = (1. - g.woodland) * (g.height_m / 1_200.).clamp(0.2, 1.);
        let fertile_land = (g.moisture * 0.7 + g.floodplain * 2.).clamp(0.2, 1.2);
        d.base + d.woodland * g.woodland + d.open_sky * open_sky + d.fertile_land * fertile_land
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
        draw.item(&DEVOTIONS, [key, 17.], ground)
            .map_or(Devotion::Ancestors, CatalogueItem::key)
    }
}

const fn craft_devotion(
    entry: Entry<Devotion>,
    [spreading_propensity, vow_propensity, exclusiveness]: [f64; 3],
    rite_affinity: Rite,
) -> DevotionFacts {
    DevotionFacts {
        entry,
        spreading_propensity,
        vow_propensity,
        exclusiveness,
        rite_affinity,
        ground: None,
    }
}

pub static DEVOTIONS: Catalogue<DevotionFacts> = Catalogue {
    id: "devotion",
    name: "Devotions",
    about: "What a people's faith turns toward: a craft its ground holds, or its ancestors, \
            the sky or the land. Each says how its faiths spread, vow and blend.",
    items: &[
        craft_devotion(
            Entry::new(Devotion::Hearth, "Hearth").about("Devotion to Fire's carried hearth."),
            [0.65, 0.45, 0.65],
            Rite::Pyre,
        ),
        craft_devotion(
            Entry::new(Devotion::Memory, "Memory").about("Devotion to Aurora's held past."),
            [0.55, 0.35, 0.50],
            Rite::Ice,
        ),
        craft_devotion(
            Entry::new(Devotion::Deep, "Deep").about("Devotion to Pressure's deep water."),
            [0.45, 0.25, 0.45],
            Rite::Burial,
        ),
        craft_devotion(
            Entry::new(Devotion::Witness, "Witness")
                .about("Devotion to Salt's unforgetting brine."),
            [0.60, 0.50, 0.70],
            Rite::Salt,
        ),
        craft_devotion(
            Entry::new(Devotion::Grove, "Grove").about("Devotion to Greenwood's tended ground."),
            [0.40, 0.30, 0.35],
            Rite::Burial,
        ),
        craft_devotion(
            Entry::new(Devotion::Threshold, "Threshold").about("Devotion to Veil's kept doors."),
            [0.70, 0.30, 0.40],
            Rite::Exposure,
        ),
        craft_devotion(
            Entry::new(Devotion::Walk, "Walk")
                .about("Devotion to Hallowed's maintained routes; its faithful always vow."),
            [0.85, 1.0, 0.80],
            Rite::Burial,
        ),
        DevotionFacts {
            ground: Some(DevotionDraw {
                base: 0.55,
                woodland: 0.35,
                open_sky: 0.,
                fertile_land: 0.,
            }),
            ..craft_devotion(
                Entry::new(Devotion::Ancestors, "Ancestors"),
                [0.25, 0.15, 0.30],
                Rite::Burial,
            )
        },
        DevotionFacts {
            ground: Some(DevotionDraw {
                base: 0.35,
                woodland: 0.,
                open_sky: 0.65,
                fertile_land: 0.,
            }),
            ..craft_devotion(
                Entry::new(Devotion::Sky, "Sky"),
                [0.75, 0.40, 0.65],
                Rite::Exposure,
            )
        },
        DevotionFacts {
            ground: Some(DevotionDraw {
                base: 0.40,
                woodland: 0.,
                open_sky: 0.,
                fertile_land: 0.55,
            }),
            ..craft_devotion(
                Entry::new(Devotion::Land, "Land"),
                [0.35, 0.20, 0.25],
                Rite::Burial,
            )
        },
    ],
};
